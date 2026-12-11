// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::undocumented_unsafe_blocks)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_untyped)]
use crate::dock::*;

impl DockState {
    /// Binds a glyph surface and its optional silhouette halo onto the two
    /// child visuals of an icon group (halo first in z-order at creation).
    pub(crate) fn bind_icon_group(
        glyph: &VisualNode,
        backdrop: &VisualNode,
        surface: Option<&IDCompositionSurface>,
        backdrop_surface: Option<&IDCompositionSurface>,
    ) {
        backdrop.set_content(backdrop_surface);
        glyph.set_content(surface);
    }

    pub(crate) fn insert_loaded_icon_surface(
        &mut self,
        key: String,
        surface: IDCompositionSurface,
        raw: Option<RawIcon>,
        upgrade_prefix_len: usize,
    ) {
        if upgrade_prefix_len == 0 {
            self.icon_retries.remove(&key);
        }
        let generation = self.next_icon_surface_gen;
        self.next_icon_surface_gen = self.next_icon_surface_gen.wrapping_add(1).max(1);
        // The glyph verdict is a single pixel scan, paid once here at load;
        // the entry caches it (and the halo surface) until the pill tone flips.
        let tone = raw.as_ref().map_or(
            opentaskbar_platform::icon_cache::GlyphTone::None,
            RawIcon::glyph_tone,
        );
        let backdrop_halo = dcomp::glyph_halo(tone, self.is_dark);
        let backdrop = match (backdrop_halo, raw.as_ref()) {
            (Some(halo), Some(raw)) => self.dcomp.create_glyph_backdrop_surface(raw, halo).ok(),
            _ => None,
        };
        self.icon_surfaces.insert(
            key,
            LoadedIconSurface {
                surface,
                generation,
                upgrade_prefix_len,
                raw,
                tone,
                backdrop_halo,
                backdrop,
            },
        );
    }

    /// Rebuilds glyph halos after a pill-tone change. Only entries whose
    /// required halo actually changed pay for a new surface, and each such
    /// entry gets a fresh generation so bound visuals rebind their backdrop.
    pub(crate) fn refresh_icon_backdrops(&mut self) {
        let pill_is_dark = self.is_dark;
        let mut entries: Vec<(String, Option<RawIcon>, Option<dcomp::GlyphHalo>)> = Vec::new();
        for (key, entry) in &self.icon_surfaces {
            let want = dcomp::glyph_halo(entry.tone, pill_is_dark);
            if want != entry.backdrop_halo {
                entries.push((key.clone(), entry.raw.clone(), want));
            }
        }
        for (key, raw, want) in entries {
            let backdrop = match (want, raw.as_ref()) {
                (Some(halo), Some(raw)) => self.dcomp.create_glyph_backdrop_surface(raw, halo).ok(),
                _ => None,
            };
            let generation = self.next_icon_surface_gen;
            self.next_icon_surface_gen = self.next_icon_surface_gen.wrapping_add(1).max(1);
            if let Some(entry) = self.icon_surfaces.get_mut(&key) {
                entry.backdrop = backdrop;
                entry.backdrop_halo = want;
                entry.generation = generation;
            }
        }
    }

    pub(crate) fn request_missing_icons(&mut self) {
        let now = Instant::now();
        let mut requested: Vec<(String, Vec<String>, Option<isize>)> = Vec::with_capacity(
            self.slots.len() + self.tray_pin_visuals.len() + self.stack_visuals.len(),
        );
        for slot in &self.slots {
            let Some(key) = slot_icon_key(slot) else {
                continue;
            };
            let candidates = if !slot.icon_candidates.is_empty() {
                slot.icon_candidates.clone()
            } else if !slot.icon_source.trim().is_empty() && !is_frame_host_exe(&slot.icon_source) {
                vec![slot.icon_source.clone()]
            } else {
                Vec::new()
            };
            requested.push((key.into_owned(), candidates, slot.rep_hwnd));
            if let Some(sec_src) = &slot.secondary_icon_source
                && !sec_src.trim().is_empty()
            {
                let sec_candidates = if !slot.secondary_icon_candidates.is_empty() {
                    slot.secondary_icon_candidates.clone()
                } else if !is_frame_host_exe(sec_src) {
                    vec![sec_src.clone()]
                } else {
                    Vec::new()
                };
                requested.push((sec_src.clone(), sec_candidates, slot.secondary_rep_hwnd));
            }
        }
        for pin in self
            .settings
            .user_pinned_background_apps
            .iter()
            .take(self.tray_pin_visuals.len())
        {
            if !pin.is_empty() {
                let resolved =
                    tray_host::resolve_pin_path(pin).unwrap_or_else(|| pin.trim().to_owned());
                let mut candidates = Vec::new();
                if !resolved.is_empty() && !resolved.starts_with("guid:") {
                    candidates.push(resolved);
                }
                if !pin.starts_with("guid:")
                    && !candidates
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(pin))
                {
                    candidates.push(pin.clone());
                }
                if !candidates.is_empty() {
                    requested.push((pin.clone(), candidates, None));
                }
            }
        }
        for sv in &self.stack_visuals {
            if !sv.path.is_empty() {
                requested.push((sv.path.clone(), vec![sv.path.clone()], None));
            }
        }

        let mut missing: Vec<IconLoadRequest> = Vec::new();
        for (key, candidates, rep_hwnd) in requested {
            // Window-keyed icons must be obtained from their own HWND first.
            // A cached executable icon might otherwise hide a Chrome profile badge.
            if key.starts_with("hwnd:") && rep_hwnd.is_some() {
                if !self.icon_surfaces.contains_key(&key)
                    && IconRetryState::should_attempt(self.icon_retries.get(&key), &candidates, now)
                    && self.in_flight_icons.insert(key.clone())
                {
                    missing.push(IconLoadRequest {
                        key,
                        candidates,
                        rep_hwnd,
                    });
                }
                continue;
            }
            if let Some(loaded) = self.icon_surfaces.get(&key) {
                let prefix_len = loaded.upgrade_prefix_len.min(candidates.len());
                if prefix_len == 0 {
                    continue;
                }
                let upgrade_candidates = candidates[..prefix_len].to_vec();
                match probe_cached_icon_candidates(&upgrade_candidates, |cand| {
                    icon_cache::read_cached_raw(cand).and_then(|raw| {
                        self.dcomp
                            .create_app_icon_surface(&raw)
                            .ok()
                            .map(|surface| (surface, raw))
                    })
                }) {
                    IconCacheProbe::PrimaryHit((surf, raw)) => {
                        self.insert_loaded_icon_surface(key, surf, Some(raw), 0);
                        continue;
                    }
                    IconCacheProbe::FallbackHit {
                        surface: (surface, raw),
                        upgrade_prefix_len,
                    } => {
                        self.insert_loaded_icon_surface(
                            key.clone(),
                            surface,
                            Some(raw),
                            upgrade_prefix_len,
                        );
                        let higher = upgrade_candidates[..upgrade_prefix_len].to_vec();
                        if IconRetryState::should_attempt(self.icon_retries.get(&key), &higher, now)
                            && self.in_flight_icons.insert(key.clone())
                        {
                            missing.push(IconLoadRequest {
                                key,
                                candidates: higher,
                                rep_hwnd: None,
                            });
                        }
                        continue;
                    }
                    IconCacheProbe::Miss => {
                        if IconRetryState::should_attempt(
                            self.icon_retries.get(&key),
                            &upgrade_candidates,
                            now,
                        ) && self.in_flight_icons.insert(key.clone())
                        {
                            missing.push(IconLoadRequest {
                                key,
                                candidates: upgrade_candidates,
                                rep_hwnd: None,
                            });
                        }
                        continue;
                    }
                }
            }
            // Fast synchronous hit from memory/disk cache before spawning a worker.
            match probe_cached_icon_candidates(&candidates, |cand| {
                icon_cache::read_cached_raw(cand).and_then(|raw| {
                    self.dcomp
                        .create_app_icon_surface(&raw)
                        .ok()
                        .map(|surface| (surface, raw))
                })
            }) {
                IconCacheProbe::PrimaryHit((surf, raw)) => {
                    self.insert_loaded_icon_surface(key, surf, Some(raw), 0);
                    continue;
                }
                IconCacheProbe::FallbackHit {
                    surface: (surface, raw),
                    upgrade_prefix_len,
                } => {
                    self.insert_loaded_icon_surface(
                        key.clone(),
                        surface,
                        Some(raw),
                        upgrade_prefix_len,
                    );
                    let upgrade_candidates = candidates[..upgrade_prefix_len].to_vec();
                    if IconRetryState::should_attempt(
                        self.icon_retries.get(&key),
                        &upgrade_candidates,
                        now,
                    ) && self.in_flight_icons.insert(key.clone())
                    {
                        missing.push(IconLoadRequest {
                            key,
                            candidates: upgrade_candidates,
                            rep_hwnd: None,
                        });
                    }
                    continue;
                }
                IconCacheProbe::Miss => {}
            }
            if !IconRetryState::should_attempt(self.icon_retries.get(&key), &candidates, now) {
                continue;
            }
            if self.in_flight_icons.insert(key.clone()) {
                missing.push(IconLoadRequest {
                    key,
                    candidates,
                    rep_hwnd,
                });
            }
        }
        if missing.is_empty() {
            return;
        }
        let rollback_keys: Vec<String> = missing.iter().map(|req| req.key.clone()).collect();
        let pending = self.pending_icons.clone();
        let hwnd_val = self.hwnd;
        let spawned = std::thread::Builder::new()
            .name("dock-icons".to_owned())
            .spawn(move || {
                let mut results = Vec::with_capacity(missing.len());
                for req in missing {
                    let window_icon = || {
                        req.rep_hwnd.filter(|&hwnd| hwnd != 0).and_then(|hwnd| {
                            icon_cache::extract_hwnd_icon_bgra(hwnd, icon_cache::ICON_PX)
                        })
                    };
                    let candidate_icon =
                        || icon_cache::resolve_first_valid(&req.candidates, icon_cache::ICON_PX);
                    let resolved = if req.key.starts_with("hwnd:") {
                        window_icon().or_else(candidate_icon)
                    } else {
                        candidate_icon().or_else(window_icon)
                    }
                    .or_else(|| {
                        req.candidates.iter().find_map(|c| {
                            if c.starts_with("guid:") {
                                return None;
                            }
                            let path = Path::new(c);
                            // Prefer a real icon from an executable target over the
                            // generic shell "unknown file" (globe) icon.
                            if path
                                .extension()
                                .and_then(|ext| ext.to_str())
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
                                && let Some(icon) = icon_cache::resolve_first_valid(
                                    std::slice::from_ref(c),
                                    icon_cache::ICON_PX,
                                )
                            {
                                return Some(icon);
                            }
                            icon_cache::instant_generic_icon_for_path(path, false)
                        })
                    })
                    .map(|(width, height, pixels)| RawIcon {
                        width,
                        height,
                        pixels: Arc::from(pixels),
                    });
                    results.push(IconLoadResult {
                        key: req.key,
                        signature: req.candidates,
                        icon: resolved,
                    });
                }
                if let Ok(mut queue) = pending.lock() {
                    queue.push(results);
                }
                unsafe {
                    let _ = PostMessageW(hwnd_val as HWND, WM_APP_ICONS, 0, 0);
                }
            });
        if spawned.is_err() {
            for key in rollback_keys {
                self.in_flight_icons.remove(&key);
            }
        }
    }

    pub(crate) fn drain_loaded_icons(&mut self) {
        let batches: Vec<Vec<IconLoadResult>> = {
            let Ok(mut queue) = self.pending_icons.lock() else {
                return;
            };
            std::mem::take(&mut *queue)
        };
        if batches.is_empty() {
            return;
        }
        let now = Instant::now();
        for batch in batches {
            for item in batch {
                self.in_flight_icons.remove(&item.key);
                if let Some(raw) = item.icon
                    && let Ok(surface) = self.dcomp.create_app_icon_surface(&raw)
                {
                    self.insert_loaded_icon_surface(item.key, surface, Some(raw), 0);
                } else {
                    let next = IconRetryState::record_failure(
                        self.icon_retries.get(&item.key),
                        item.signature,
                        now,
                    );
                    self.icon_retries.insert(item.key, next);
                }
            }
        }
        self.update_visuals();
    }

    pub(crate) fn refresh_folder_snapshot_async(&mut self, path: &str) {
        if path.trim().is_empty() {
            return;
        }
        let Some(scan_gen) = self.folder_snapshots.mark_in_flight(path) else {
            return;
        };
        let folder_path = path.to_owned();
        let key = canonical_folder_key(&folder_path);
        let pending = self.pending_folder_snapshots.clone();
        let hwnd_val = self.hwnd;
        let spawned = std::thread::Builder::new()
            .name("dock-folder-snap".to_owned())
            .spawn(move || {
                let result = match read_stack_entries_bounded(
                    &folder_path,
                    layout::STACK_FLYOUT_MAX_ITEMS,
                ) {
                    Some((entries, total_count)) => FolderSnapshotResult {
                        key,
                        generation: scan_gen,
                        entries: Some(entries),
                        total_count,
                        refreshed_at: Instant::now(),
                    },
                    None => FolderSnapshotResult {
                        key,
                        generation: scan_gen,
                        entries: None,
                        total_count: 0,
                        refreshed_at: Instant::now(),
                    },
                };
                if let Ok(mut queue) = pending.lock() {
                    queue.push(result);
                }
                unsafe {
                    let _ = PostMessageW(hwnd_val as HWND, WM_APP_FOLDER_SNAPSHOT, 0, 0);
                }
            });
        if spawned.is_err() {
            self.folder_snapshots.clear_in_flight(path, scan_gen);
        }
    }

    pub(crate) fn drain_folder_snapshots(&mut self) {
        let updates: Vec<FolderSnapshotResult> = {
            let Ok(mut queue) = self.pending_folder_snapshots.lock() else {
                return;
            };
            std::mem::take(&mut *queue)
        };
        if updates.is_empty() {
            return;
        }
        let mut any_applied = false;
        for update in updates {
            any_applied |= self.folder_snapshots.complete(update);
        }
        self.folder_snapshots.prune(&self.settings.stack_folders);
        if any_applied && self.hovered_stack.is_some() {
            self.tooltip_cache = None;
            self.update_visuals();
        }
    }
}
