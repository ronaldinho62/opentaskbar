// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr, clippy::undocumented_unsafe_blocks)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::map_unwrap_or, clippy::redundant_closure_for_method_calls)]
use crate::dock::dcomp::*;

impl DcompEngine {
    pub fn new(hwnd: usize) -> Result<Self> {
        let d3d_device = design::spatial_glass::shared_d3d11_device()?;
        // Stroke styles and device contexts must use the shared device's factory or EndDraw can
        // fail with D2DERR_WRONG_FACTORY.
        let (d2d_factory, d2d_device) = design::spatial_glass::shared_d2d_resources()?;

        let dwrite_factory: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let font_name = HSTRING::from(design::fonts::dwrite_ui_family_for_weight(500).as_str());
        let locale = HSTRING::from(design::fonts::ui_locale().as_str());
        let tooltip_format = unsafe {
            let fmt = dwrite_factory.CreateTextFormat(
                &font_name,
                None,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                design::fonts::scaled_size(12.0),
                &locale,
            )?;
            fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            if let Ok(ellipsis) = dwrite_factory.CreateEllipsisTrimmingSign(&fmt) {
                let _ = fmt.SetTrimming(&trim, &ellipsis);
            }
            fmt
        };
        let fallback_format = unsafe {
            let fmt = dwrite_factory.CreateTextFormat(
                &font_name,
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                design::fonts::scaled_size(18.0),
                &locale,
            )?;
            fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt
        };

        // OpenType `tnum` (tabular lining figures) cached once per engine instance.
        let tnum_typo = unsafe {
            let typo = dwrite_factory.CreateTypography()?;
            let _ = typo
                .AddFontFeature(windows::Win32::Graphics::DirectWrite::DWRITE_FONT_FEATURE {
                nameTag:
                    windows::Win32::Graphics::DirectWrite::DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            });
            typo
        };
        let stroke_props = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            ..Default::default()
        };
        let round_stroke: ID2D1StrokeStyle =
            unsafe { d2d_factory.CreateStrokeStyle(&stroke_props, None)?.into() };

        let dcomp_device: IDCompositionDevice = unsafe { DCompositionCreateDevice2(&d2d_device)? };
        let target = unsafe {
            dcomp_device.CreateTargetForHwnd(HWND(hwnd as *mut core::ffi::c_void), true)?
        };
        let root = unsafe { dcomp_device.CreateVisual()? };
        unsafe {
            root.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            root.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            target.SetRoot(&root)?;
        }

        Ok(Self {
            dirty: Rc::new(Cell::new(true)),
            root_alpha: Cell::new(None),
            root_x: Cell::new(None),
            root_y: Cell::new(None),
            glyph_formats: RefCell::new(HashMap::new()),
            _d3d_device: d3d_device,
            d2d_factory,
            _d2d_device: d2d_device,
            dwrite_factory,
            tooltip_format,
            fallback_format,
            text_formats: Mutex::new(HashMap::new()),
            tnum_typo,
            round_stroke,
            dcomp_device,
            _target: target,
            root,
        })
    }

    pub fn create_node(&self) -> Result<VisualNode> {
        unsafe {
            let visual = self.dcomp_device.CreateVisual()?;
            visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
            let transform = self.dcomp_device.CreateMatrixTransform()?;
            visual.SetTransform(&transform)?;
            let opacity = visual.cast().ok();
            Ok(VisualNode {
                visual,
                transform,
                opacity,
                state: Rc::default(),
                dirty: self.dirty.clone(),
            })
        }
    }

    pub fn create_rect_clip(&self) -> Result<IDCompositionRectangleClip> {
        let clip = unsafe { self.dcomp_device.CreateRectangleClip()? };
        CLIPS.with_borrow_mut(|clips| {
            clips.retain(|_, v| v.dirty.strong_count() > 0);
            clips.insert(
                clip.as_raw() as usize,
                ClipState {
                    dirty: Rc::downgrade(&self.dirty),
                    bounds: [None; 4],
                    radii: [None; 8],
                },
            );
        });
        Ok(clip)
    }

    pub fn update_clip_rect(
        clip: &IDCompositionRectangleClip,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    ) {
        CLIPS.with_borrow_mut(|clips| {
            let mut state = clips.get_mut(&(clip.as_raw() as usize));
            unsafe {
                update_clip_value(&mut state, |s| &mut s.bounds[0], left, |v| clip.SetLeft2(v));
                update_clip_value(&mut state, |s| &mut s.bounds[1], top, |v| clip.SetTop2(v));
                update_clip_value(
                    &mut state,
                    |s| &mut s.bounds[2],
                    right.max(left),
                    |v| clip.SetRight2(v),
                );
                update_clip_value(
                    &mut state,
                    |s| &mut s.bounds[3],
                    bottom.max(top),
                    |v| clip.SetBottom2(v),
                );
            }
        });
    }

    /// Updates a DirectComposition clip to a rounded capsule matching the dock pill inner edge
    /// so scrolled widgets and controls never bleed outside the rounded corners.
    #[allow(clippy::too_many_arguments)]
    pub fn update_rounded_clip_rect(
        clip: &IDCompositionRectangleClip,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        top_radius: f32,
        bottom_radius: f32,
    ) {
        let w = (right - left).max(0.0);
        let h = (bottom - top).max(0.0);
        let max_r = (w * 0.5).min(h * 0.5);
        let tr = top_radius.clamp(0.0, max_r);
        let br = bottom_radius.clamp(0.0, max_r);
        Self::update_clip_rect(clip, left, top, right, bottom);
        CLIPS.with_borrow_mut(|clips| {
            let mut state = clips.get_mut(&(clip.as_raw() as usize));
            unsafe {
                update_clip_value(
                    &mut state,
                    |s| &mut s.radii[0],
                    tr,
                    |v| clip.SetTopLeftRadiusX2(v),
                );
                update_clip_value(
                    &mut state,
                    |s| &mut s.radii[1],
                    tr,
                    |v| clip.SetTopLeftRadiusY2(v),
                );
                update_clip_value(
                    &mut state,
                    |s| &mut s.radii[2],
                    tr,
                    |v| clip.SetTopRightRadiusX2(v),
                );
                update_clip_value(
                    &mut state,
                    |s| &mut s.radii[3],
                    tr,
                    |v| clip.SetTopRightRadiusY2(v),
                );
                update_clip_value(
                    &mut state,
                    |s| &mut s.radii[4],
                    br,
                    |v| clip.SetBottomLeftRadiusX2(v),
                );
                update_clip_value(
                    &mut state,
                    |s| &mut s.radii[5],
                    br,
                    |v| clip.SetBottomLeftRadiusY2(v),
                );
                update_clip_value(
                    &mut state,
                    |s| &mut s.radii[6],
                    br,
                    |v| clip.SetBottomRightRadiusX2(v),
                );
                update_clip_value(
                    &mut state,
                    |s| &mut s.radii[7],
                    br,
                    |v| clip.SetBottomRightRadiusY2(v),
                );
            }
        });
    }

    /// Creates a directional edge-fade scrim + crisp Fluent chevron button for overflowing dock scroll.
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    pub fn create_scroll_edge_surface(
        &self,
        is_left: bool,
        width_px: u32,
        height_px: u32,
        radius_px: f32,
        pill_rgb: Rgb,
        show_scrim: bool,
        is_dark: bool,
        hovered: bool,
        dpi: f32,
    ) -> Result<IDCompositionSurface> {
        let pal = design::active_palette(is_dark);
        self.draw_surface(width_px, height_px, |dc, w, h| unsafe {
            if show_scrim {
                let (start_x, end_x) = if is_left { (0.0, w) } else { (w, 0.0) };
                let grad = linear_grad_brush(
                    dc,
                    (start_x, 0.0),
                    (end_x, 0.0),
                    &[
                        (0.0, color_rgba(pill_rgb.0, pill_rgb.1, pill_rgb.2, 0.94)),
                        (0.55, color_rgba(pill_rgb.0, pill_rgb.1, pill_rgb.2, 0.72)),
                        (1.0, color_rgba(pill_rgb.0, pill_rgb.1, pill_rgb.2, 0.0)),
                    ],
                )?;

                let pad_v = (1.0 * dpi).max(1.0);
                let r = (radius_px - dpi).clamp(0.0, ((h - pad_v * 2.0) * 0.5).max(0.0));
                // Clip a wider rounded rect to keep both left (`19,0,0,19`) and right (`0,19,19,0`)
                // scroll overlays flush with the outer rounded corners of the dock pill (exact reference parity).
                dc.PushAxisAlignedClip(
                    &rect(0.0, pad_v, w, h - pad_v),
                    windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                );
                let (rl, rr_x) = if is_left {
                    (0.0, w + r * 2.0)
                } else {
                    (-(r * 2.0), w)
                };
                dc.FillRoundedRectangle(&rrect(rl, pad_v, rr_x, h - pad_v, r), &grad);
                dc.PopAxisAlignedClip();
            }

            // Crisp hover highlight pill behind the chevron
            let pill_sz = (22.0 * dpi).min(h - 8.0 * dpi).max(14.0);
            let cx = if is_left { w * 0.40 } else { w * 0.60 };
            let cy = h * 0.5;
            let pill_rc = rect(
                cx - pill_sz * 0.5,
                cy - pill_sz * 0.5,
                cx + pill_sz * 0.5,
                cy + pill_sz * 0.5,
            );
            if hovered {
                let hb = dc.CreateSolidColorBrush(
                    &if is_dark {
                        color_rgba(0xff, 0xff, 0xff, 0.14)
                    } else {
                        color_rgba(0x18, 0x18, 0x1b, 0.10)
                    },
                    None,
                )?;
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: pill_rc,
                        radiusX: 7.0 * dpi,
                        radiusY: 7.0 * dpi,
                    },
                    &hb,
                );
            }

            let glyph = icons::glyph_for_icon(if is_left {
                AppIcon::ChevronLeft
            } else {
                AppIcon::ChevronRight
            });
            let ink = if hovered {
                pal.accent
            } else {
                pal.text_primary
            };
            draw_fluent_str_d2d(
                self,
                dc,
                glyph,
                pill_rc,
                13.0 * dpi,
                ink,
                if hovered { 1.0 } else { 0.88 },
            )?;
            Ok(())
        })
    }

    pub fn add_child(&self, parent: &IDCompositionVisual, child: &VisualNode) {
        unsafe {
            if parent.AddVisual(&child.visual, false, None).is_ok() {
                self.dirty.set(true);
            }
        }
    }

    pub fn remove_all_children(&self, parent: &IDCompositionVisual) {
        unsafe {
            if parent.RemoveAllVisuals().is_ok() {
                self.dirty.set(true);
            }
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty.set(true);
    }
    pub fn commit_if_dirty(&mut self) -> bool {
        if !self.dirty.get() {
            return false;
        }
        self.commit();
        !self.dirty.get()
    }
    pub fn commit(&self) {
        unsafe {
            self.dirty.set(self.dcomp_device.Commit().is_err());
        }
    }

    pub fn set_root_offset_y(&self, offset_y_px: f32) {
        unsafe {
            let v = offset_y_px;
            if v.is_finite() && self.root_y.get() != Some(v) && self.root.SetOffsetY2(v).is_ok() {
                self.root_y.set(Some(v));
                self.dirty.set(true);
            }
        }
    }

    /// Drops every cached chip/island text format so `ui_font_family`, `ui_font_size` and
    /// `InterfaceFont` changes apply on the next redraw instead of after a restart.
    pub fn clear_text_format_cache(&self) {
        self.glyph_formats.borrow_mut().clear();
        self.text_formats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Fades the whole DComp tree to `to`. A DirectComposition animation runs on the
    /// compositor (zero UI-thread frames); falls back to an instant opacity set.
    pub fn animate_root_opacity(&self, from: f32, to: f32, duration_secs: f32) {
        let Ok(visual) = self.root.cast::<IDCompositionVisual3>() else {
            return;
        };
        if ![from, to, duration_secs].iter().all(|v| v.is_finite()) {
            return;
        }
        let from = from.clamp(0.0, 1.0);
        let to = to.clamp(0.0, 1.0);
        if (duration_secs <= 0.001 || (to - from).abs() <= 0.001)
            && self.root_alpha.get() == Some(to)
        {
            return;
        }
        if self.try_animate_opacity(&visual, from, to, duration_secs) {
            self.root_alpha.set(None);
            return;
        }
        // SAFETY: the root visual is a live COM object owned by the UI thread.
        if unsafe { visual.SetOpacity2(to) }.is_ok() {
            self.root_alpha.set(Some(to));
            self.dirty.set(true);
        }
    }

    /// Pre-renders a small (`96x96` px) soft radial gradient blob used as one layer of the
    /// Media widget's compositor-driven Adaptive Ambient Background mesh gradient.
    pub(crate) fn create_ambient_blob_surface(&self, color: Rgb) -> Result<IDCompositionSurface> {
        let edge = crate::widgets::media_ambient::AMBIENT_BLOB_EDGE_PX;
        self.draw_surface(edge, edge, |dc, w, h| unsafe {
            let wf = w;
            let hf = h;
            let center = Vector2 {
                X: wf * 0.5,
                Y: hf * 0.5,
            };
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_rgba(color.0, color.1, color.2, 0.90),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.42,
                    color: color_rgba(color.0, color.1, color.2, 0.54),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.76,
                    color: color_rgba(color.0, color.1, color.2, 0.16),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_rgba(color.0, color.1, color.2, 0.0),
                },
            ];
            let collection = dc.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )?;
            let props = windows::Win32::Graphics::Direct2D::D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center,
                gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                radiusX: wf * 0.5,
                radiusY: hf * 0.5,
            };
            let brush = dc.CreateRadialGradientBrush(&props, None, &collection)?;
            dc.FillRectangle(&rect(0.0, 0.0, wf, hf), &brush);
            Ok(())
        })
    }

    /// Drives one ambient gradient blob either statically or with an infinite, zero-CPU
    /// DirectComposition sinusoidal compositor animation on `M31`/`M32` translation.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_ambient_blob_motion(
        &self,
        node: &VisualNode,
        base_x: f32,
        base_y: f32,
        amp_x: f32,
        amp_y: f32,
        scale_x: f32,
        scale_y: f32,
        cycle_secs: Option<f32>,
        phase_x_deg: f32,
        phase_y_deg: f32,
    ) {
        let Some(period) = cycle_secs.filter(|p| p.is_finite() && *p > 0.1) else {
            node.set_transform(scale_x, scale_y, base_x, base_y);
            return;
        };
        let freq = 1.0 / period;
        // SAFETY: `node.transform` and `self.dcomp_device` are live UI-thread COM objects.
        unsafe {
            let mat = Matrix3x2 {
                M11: scale_x.max(0.01),
                M12: 0.0,
                M21: 0.0,
                M22: scale_y.max(0.01),
                M31: base_x,
                M32: base_y,
            };
            if node.transform.SetMatrix(&mat).is_err() {
                return;
            }
            // Invalidate cached static matrix before binding element animations so a partial
            // failure (e.g. X succeeds, Y fails) always restores the clean static matrix.
            node.state.matrix.set(None);
            if let (Ok(anim_x), Ok(anim_y)) = (
                self.dcomp_device.CreateAnimation(),
                self.dcomp_device.CreateAnimation(),
            ) && anim_x
                .AddSinusoidal(0.0, base_x, amp_x, freq, phase_x_deg)
                .is_ok()
                && anim_x
                    .AddRepeat(f64::from(period), f64::from(period))
                    .is_ok()
                && anim_y
                    .AddSinusoidal(0.0, base_y, amp_y, freq, phase_y_deg)
                    .is_ok()
                && anim_y
                    .AddRepeat(f64::from(period), f64::from(period))
                    .is_ok()
                && node.transform.SetMatrixElement(2, 0, &anim_x).is_ok()
                && node.transform.SetMatrixElement(2, 1, &anim_y).is_ok()
            {
                self.dirty.set(true);
            } else {
                // Unconditionally overwrite the matrix to clear any partially bound X animation.
                let _ = node.transform.SetMatrix(&mat);
                node.state.matrix.set(Some([
                    scale_x.max(0.01),
                    scale_y.max(0.01),
                    base_x,
                    base_y,
                    0.0,
                    0.0,
                    0.0,
                ]));
                self.dirty.set(true);
            }
        }
    }

    /// Loops `node`'s opacity between `low` and 1.0 on the compositor clock,
    /// starting fully opaque. The next static `set_opacity` replaces it.
    pub(crate) fn pulse_node_opacity(&self, node: &VisualNode, low: f32, period_secs: f32) {
        let Some(visual) = &node.opacity else {
            return;
        };
        let amplitude = (1.0 - low.clamp(0.0, 1.0)) * 0.5;
        let period = f64::from(period_secs.max(0.1));
        // SAFETY: the visual and device are live COM objects owned by the UI thread.
        unsafe {
            if let Ok(animation) = self.dcomp_device.CreateAnimation()
                && animation
                    .AddSinusoidal(
                        0.0,
                        1.0 - amplitude,
                        amplitude,
                        1.0 / period_secs.max(0.1),
                        90.0,
                    )
                    .is_ok()
                && animation.AddRepeat(period, period).is_ok()
                && visual.SetOpacity(&animation).is_ok()
            {
                node.state.alpha.set(None);
                self.dirty.set(true);
            }
        }
    }

    pub(crate) fn animate_node_opacity(
        &self,
        node: &VisualNode,
        from: f32,
        to: f32,
        duration_secs: f32,
    ) {
        if let Some(visual) = &node.opacity
            && self.try_animate_opacity(visual, from, to, duration_secs)
        {
            node.state.alpha.set(None);
            return;
        }
        node.set_opacity(to);
    }

    fn try_animate_opacity(
        &self,
        visual: &IDCompositionVisual3,
        from: f32,
        to: f32,
        duration_secs: f32,
    ) -> bool {
        // SAFETY: the visual and device are live COM objects owned by the UI thread.
        unsafe {
            if duration_secs > 0.001
                && (to - from).abs() > 0.001
                && let Ok(animation) = self.dcomp_device.CreateAnimation()
                && animation
                    .AddCubic(0.0, from, (to - from) / duration_secs, 0.0, 0.0)
                    .is_ok()
                && animation.End(f64::from(duration_secs), to).is_ok()
                && visual.SetOpacity(&animation).is_ok()
            {
                self.dirty.set(true);
                return true;
            }
        }
        false
    }

    /// Returns a cached chip text format; only the first request per (size, weight, alignment)
    /// creates COM objects, later redraws just AddRef the existing format.
    pub(crate) fn cached_text_format(
        &self,
        size: f32,
        bold: bool,
        align: u8,
    ) -> Result<IDWriteTextFormat> {
        let key = ((size * 2.0) as u16, bold, align);
        if let Some(cached) = self
            .text_formats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
        {
            return Ok(cached.clone());
        }
        unsafe {
            let fmt = self.dwrite_factory.CreateTextFormat(
                &HSTRING::from(
                    design::fonts::dwrite_ui_family_for_weight(if bold { 600 } else { 500 })
                        .as_str(),
                ),
                None,
                if bold {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_MEDIUM
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                &HSTRING::from(design::fonts::ui_locale().as_str()),
            )?;
            let al = match align {
                1 => windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING,
                2 => windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_TRAILING,
                _ => DWRITE_TEXT_ALIGNMENT_CENTER,
            };
            fmt.SetTextAlignment(al)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt.SetWordWrapping(
                windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_NO_WRAP,
            )?;
            let trim = windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING {
                granularity:
                    windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            if let Ok(ellipsis) = self.dwrite_factory.CreateEllipsisTrimmingSign(&fmt) {
                let _ = fmt.SetTrimming(&trim, &ellipsis);
            }
            self.text_formats
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key, fmt.clone());
            Ok(fmt)
        }
    }

    /// Horizontal auto-hide slide for left/right docks.
    pub fn set_root_offset_x(&self, offset_x_px: f32) {
        unsafe {
            let v = offset_x_px;
            if v.is_finite() && self.root_x.get() != Some(v) && self.root.SetOffsetX2(v).is_ok() {
                self.root_x.set(Some(v));
                self.dirty.set(true);
            }
        }
    }
}

impl DcompEngine {
    /// Draws the Dynamic Island capsule (Notch: top-flush with rounded bottom corners,
    /// Floating: fully rounded pill), border, symmetric `‹`/`›` navigation, clickable page
    /// dots, the compact expand chevron and the Strip layout hairline dividers.
    pub fn create_island_chrome_surface(
        &self,
        r: &IslandChromeRender<'_>,
    ) -> Result<IDCompositionSurface> {
        let pal = design::active_palette(r.is_dark);
        let dpi = r.dpi.max(0.5);
        let w_px = (r.width_dips * dpi).ceil().max(1.0) as u32;
        let h_px = (r.height_dips * dpi).ceil().max(1.0) as u32;
        let ink = if r.is_dark {
            (0xff_u8, 0xff_u8, 0xff_u8)
        } else {
            (0x18_u8, 0x18_u8, 0x1b_u8)
        };
        let fmt_line = match r.lyric_pill {
            Some(_) if r.minimal => {
                Some(self.cached_text_format(design::fonts::scaled_size(11.5), true, 0)?)
            }
            _ => None,
        };

        self.draw_surface(w_px, h_px, |dc, _w, _h| unsafe {
            let prev = set_dpi_transform(dc, dpi);
            let w = r.width_dips;
            let h = r.height_dips;
            let stroke = r.border_width_dips.clamp(0.0, 8.0);
            let radius = r.radius_dips.clamp(0.0, (h * 0.5).min(w * 0.5));
            let fill_rgb = if r.background == SurfaceBackground::TrueBlack {
                (0_u8, 0_u8, 0_u8)
            } else {
                r.fill_rgb
            };
            let fill_alpha = match r.background {
                SurfaceBackground::None => 0.0,
                SurfaceBackground::Solid | SurfaceBackground::TrueBlack => 1.0,
                SurfaceBackground::Glass if r.glass_host_active => 0.0,
                SurfaceBackground::Glass => r.opacity.clamp(0.1, 1.0),
            };
            let inset = stroke * 0.5;
            // Notch: extend the rounded rect above the surface so only the bottom
            // corners are rounded and the top edge stays razor-flat at y = 0.
            let capsule = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: inset,
                    top: if r.top_flush { -radius } else { inset },
                    right: w - inset,
                    bottom: h - inset,
                },
                radiusX: radius,
                radiusY: radius,
            };
            if fill_alpha > 0.0 {
                let bg = dc.CreateSolidColorBrush(
                    &color_rgba(fill_rgb.0, fill_rgb.1, fill_rgb.2, fill_alpha),
                    None,
                )?;
                dc.FillRoundedRectangle(&capsule, &bg);
            }
            if stroke > 0.0
                && r.background != SurfaceBackground::None
                && r.background != SurfaceBackground::TrueBlack
                && !(r.glass_host_active && r.background == SurfaceBackground::Glass)
            {
                let bd_alpha = if r.is_dark { 0.14 } else { 0.12 };
                let bd = dc.CreateSolidColorBrush(
                    &color_rgba(r.border_rgb.0, r.border_rgb.1, r.border_rgb.2, bd_alpha),
                    None,
                )?;
                dc.DrawRoundedRectangle(&capsule, &bd, stroke, None);
            }

            let show_nav = !r.minimal && !r.bare && r.controls_visible;
            // Strip layout: one physical-pixel hairlines between packed widgets.
            // Strip dividers belong to the widgets, not the control chrome: keep
            // them visible even while nav chevrons/dots are hover-hidden.
            if !r.minimal && !r.bare && !r.dividers_dips.is_empty() {
                let header = r.layout.chip_top + r.layout.chip_h;
                let div = dc.CreateSolidColorBrush(
                    &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.16 } else { 0.14 }),
                    None,
                )?;
                for x in r.dividers_dips {
                    let (left, right) = hairline_bounds_dips(*x, dpi);
                    dc.FillRectangle(
                        &D2D_RECT_F {
                            left,
                            top: r.layout.chip_top + 8.0,
                            right,
                            bottom: (header - 8.0).max(r.layout.chip_top + 9.0),
                        },
                        &div,
                    );
                }
            }

            let draw_btn =
                |btn: IslandButton, rect: (f32, f32, f32, f32), glyph: &str| -> Result<()> {
                    let is_pressed = r.pressed_btn == Some(btn);
                    let is_hovered = r.hovered_btn == Some(btn);
                    let (l, t, rr, b) = rect;
                    if is_pressed || is_hovered {
                        let alpha = if is_pressed {
                            0.16
                        } else if r.is_dark {
                            0.10
                        } else {
                            0.08
                        };
                        let hb = dc
                            .CreateSolidColorBrush(&color_rgba(ink.0, ink.1, ink.2, alpha), None)?;
                        let br = island_geo::BUTTON_RADIUS_DIPS.max(6.0);
                        dc.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: l,
                                    top: t,
                                    right: rr,
                                    bottom: b,
                                },
                                radiusX: br,
                                radiusY: br,
                            },
                            &hb,
                        );
                    }
                    draw_fluent_str_d2d(
                        self,
                        dc,
                        glyph,
                        D2D_RECT_F {
                            left: l,
                            top: t,
                            right: rr,
                            bottom: b,
                        },
                        12.0,
                        pal.text_primary,
                        if is_hovered || is_pressed { 0.98 } else { 0.78 },
                    )
                };

            if show_nav && let Some(rect) = r.layout.prev {
                draw_btn(
                    IslandButton::Prev,
                    rect,
                    icons::glyph_for_icon(AppIcon::ChevronLeft),
                )?;
            }
            if show_nav && let Some(rect) = r.layout.next {
                draw_btn(
                    IslandButton::Next,
                    rect,
                    icons::glyph_for_icon(AppIcon::ChevronRight),
                )?;
            }
            if show_nav
                && r.show_pin
                && let Some(rect) = r.layout.pin
            {
                // Pin (E718) / pinned fill (E841).
                let glyph = if r.pinned { "\u{E841}" } else { "\u{E718}" };
                draw_btn(IslandButton::Pin, rect, glyph)?;
            }
            if show_nav && let Some(rect) = r.layout.expand {
                // Segoe Fluent / MDL2: U+E70E = ChevronUp (collapse), U+E70D = ChevronDown (expand).
                let glyph = if r.expanded { "\u{E70E}" } else { "\u{E70D}" };
                draw_btn(IslandButton::Expand, rect, glyph)?;
            }

            // Page indicator: 6 DIP dots, the active page a 14×6 DIP pill.
            let dots = if show_nav {
                r.layout.dots.as_slice()
            } else {
                &[]
            };
            for (page, (l, t, rr, b)) in dots {
                let active = *page == r.current_page;
                let hovered = r.hovered_btn == Some(IslandButton::Dot(*page as u8));
                let (color, alpha) = if active {
                    (pal.text_primary, 0.92)
                } else if hovered {
                    (pal.text_primary, 0.62)
                } else {
                    (pal.text_secondary, 0.38)
                };
                let brush =
                    dc.CreateSolidColorBrush(&color_rgba(color.0, color.1, color.2, alpha), None)?;
                let dot_r = (b - t) * 0.5;
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: *l,
                            top: *t,
                            right: *rr,
                            bottom: *b,
                        },
                        radiusX: dot_r,
                        radiusY: dot_r,
                    },
                    &brush,
                );
            }

            let wave_on = r.waveform_active;
            if r.minimal {
                // Slim resting capsule: `line [waveform]`, symmetric side reserves.
                let pad = (radius * 0.55).clamp(10.0, 16.0);
                let side: f32 = if wave_on { 22.0 } else { 0.0 };
                if let (Some(text), Some(fmt)) = (r.lyric_pill, fmt_line.as_ref())
                    && !text.is_empty()
                {
                    let left = pad + side + if side > 0.0 { 4.0 } else { 0.0 };
                    let right = (w - left).max(left + 1.0);
                    let wtxt: Vec<u16> = text.encode_utf16().collect();
                    if let Ok(text_layout) =
                        self.dwrite_factory
                            .CreateTextLayout(&wtxt, fmt, right - left, h.max(1.0))
                    {
                        let brush = dc.CreateSolidColorBrush(
                            &color_rgba(
                                pal.text_primary.0,
                                pal.text_primary.1,
                                pal.text_primary.2,
                                0.94,
                            ),
                            None,
                        )?;
                        dc.DrawTextLayout(
                            Vector2 { X: left, Y: 0.0 },
                            &text_layout,
                            &brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                }
            }
            dc.SetTransform(&prev);
            Ok(())
        })
    }

    /// Transient Dynamic Island overlay drawn into the single lazily allocated overlay node:
    /// N1 system HUD pill (icon, title and a smooth
    /// progress bar or badge) and O5 notification pill (app badge, title, one-line body, `×`).
    /// The capsule background comes from the chrome surface underneath.
    pub fn create_island_overlay_surface(
        &self,
        r: &IslandOverlayRender<'_>,
    ) -> Result<IDCompositionSurface> {
        let pal = design::active_palette(r.is_dark);
        let dpi = r.dpi.max(0.5);
        let layout = r.layout;
        let w_px = (layout.width * dpi).ceil().max(1.0) as u32;
        let h_px = (layout.height * dpi).ceil().max(1.0) as u32;
        let ink = if r.is_dark {
            (0xff_u8, 0xff_u8, 0xff_u8)
        } else {
            (0x00_u8, 0x00_u8, 0x00_u8)
        };
        let fmt_small = self.cached_text_format(design::fonts::scaled_size(10.5), false, 1)?;
        let fmt_title = self.cached_text_format(design::fonts::scaled_size(13.0), true, 1)?;
        let fmt_body = self.cached_text_format(design::fonts::scaled_size(11.0), false, 1)?;
        let fmt_value = self.cached_text_format(design::fonts::scaled_size(11.0), true, 2)?;
        let fmt_button = self.cached_text_format(design::fonts::scaled_size(11.0), true, 0)?;
        let fmt_badge = self.cached_text_format(design::fonts::scaled_size(14.0), true, 0)?;
        let accent = pal.widget_accent;

        self.draw_surface(w_px, h_px, |dc, _w, _h| unsafe {
            let mut prev = Matrix3x2::identity();
            dc.GetTransform(&mut prev);
            dc.SetTransform(&Matrix3x2 {
                M11: dpi,
                M12: 0.0,
                M21: 0.0,
                M22: dpi,
                M31: prev.M31,
                M32: prev.M32,
            });
            let rect = |rc: (f32, f32, f32, f32)| D2D_RECT_F {
                left: rc.0,
                top: rc.1,
                right: rc.2,
                bottom: rc.3,
            };
            let rounded = |rc: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
                rect: rc,
                radiusX: radius,
                radiusY: radius,
            };
            let p_brush = dc.CreateSolidColorBrush(
                &color_rgba(
                    pal.text_primary.0,
                    pal.text_primary.1,
                    pal.text_primary.2,
                    0.98,
                ),
                None,
            )?;
            let s_brush = dc.CreateSolidColorBrush(
                &color_rgba(
                    pal.text_secondary.0,
                    pal.text_secondary.1,
                    pal.text_secondary.2,
                    0.92,
                ),
                None,
            )?;
            let white = dc.CreateSolidColorBrush(&color_rgba(0xff, 0xff, 0xff, 0.98), None)?;
            let draw_text =
                |text: &str,
                 fmt: &IDWriteTextFormat,
                 rc: D2D_RECT_F,
                 brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush| {
                    if text.is_empty() {
                        return;
                    }
                    let wtxt: Vec<u16> = text.encode_utf16().collect();
                    if let Ok(text_layout) = self.dwrite_factory.CreateTextLayout(
                        &wtxt,
                        fmt,
                        (rc.right - rc.left).max(1.0),
                        (rc.bottom - rc.top).max(1.0),
                    ) {
                        dc.DrawTextLayout(
                            Vector2 {
                                X: rc.left,
                                Y: rc.top,
                            },
                            &text_layout,
                            brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                };
            // Tinted disc behind the leading icon / badge.
            let icon_disc = |tint: Rgb, alpha: f32| -> Result<()> {
                let (l, t, rr, b) = layout.icon;
                let radius = ((rr - l).min(b - t) * 0.5).max(1.0);
                let brush =
                    dc.CreateSolidColorBrush(&color_rgba(tint.0, tint.1, tint.2, alpha), None)?;
                dc.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: Vector2 {
                            X: (l + rr) * 0.5,
                            Y: (t + b) * 0.5,
                        },
                        radiusX: radius,
                        radiusY: radius,
                    },
                    &brush,
                );
                Ok(())
            };

            match &r.content {
                IslandOverlayContent::Hud {
                    icon,
                    title,
                    subtitle,
                    progress,
                    accent_rgb,
                } => {
                    let tint = accent_rgb.unwrap_or(accent);
                    icon_disc(tint, if r.is_dark { 0.22 } else { 0.16 })?;
                    draw_fluent_str_d2d(self, dc, icon, rect(layout.icon), 15.0, tint, 0.98)?;
                    draw_text(title, &fmt_title, rect(layout.title), &p_brush);
                    match (progress.filter(|p| p.is_finite()), layout.progress) {
                        (Some(level), Some(bar)) => {
                            draw_text(subtitle, &fmt_value, rect(layout.subtitle), &s_brush);
                            let bar = rect(bar);
                            let radius = ((bar.bottom - bar.top) * 0.5).max(1.0);
                            let track = dc.CreateSolidColorBrush(
                                &color_rgba(
                                    ink.0,
                                    ink.1,
                                    ink.2,
                                    if r.is_dark { 0.16 } else { 0.10 },
                                ),
                                None,
                            )?;
                            dc.FillRoundedRectangle(&rounded(bar, radius), &track);
                            let fill_w = (bar.right - bar.left) * level.clamp(0.0, 1.0);
                            if fill_w >= 1.0 {
                                let fill = dc.CreateSolidColorBrush(
                                    &color_rgba(tint.0, tint.1, tint.2, 0.96),
                                    None,
                                )?;
                                dc.FillRoundedRectangle(
                                    &rounded(
                                        D2D_RECT_F {
                                            right: bar.left + fill_w.max(radius * 2.0),
                                            ..bar
                                        },
                                        radius,
                                    ),
                                    &fill,
                                );
                            }
                        }
                        _ if !subtitle.is_empty() => {
                            // Badge pill (Caps Lock, keyboard layout, network, Bluetooth).
                            let mut badge = rect(layout.subtitle);
                            let text_w = subtitle.chars().count() as f32 * 6.4 + 16.0;
                            badge.left = (badge.right - text_w).max(badge.left);
                            let badge_brush = dc.CreateSolidColorBrush(
                                &color_rgba(
                                    tint.0,
                                    tint.1,
                                    tint.2,
                                    if r.is_dark { 0.24 } else { 0.16 },
                                ),
                                None,
                            )?;
                            let radius = ((badge.bottom - badge.top) * 0.5).max(1.0);
                            dc.FillRoundedRectangle(&rounded(badge, radius), &badge_brush);
                            draw_text(subtitle, &fmt_button, badge, &p_brush);
                        }
                        _ => {}
                    }
                }
                IslandOverlayContent::Notification {
                    app_name,
                    title,
                    body,
                } => {
                    icon_disc(accent, 0.92)?;
                    let initial: String = app_name
                        .chars()
                        .find(|c| c.is_alphanumeric())
                        .map(|c| c.to_uppercase().collect())
                        .unwrap_or_else(|| "\u{2022}".to_owned());
                    draw_text(&initial, &fmt_badge, rect(layout.icon), &white);
                    draw_text(app_name, &fmt_small, rect(layout.subtitle), &s_brush);
                    draw_text(title, &fmt_title, rect(layout.title), &p_brush);
                    draw_text(body, &fmt_body, rect(layout.body), &s_brush);
                }
            }

            for (button, rc) in &layout.buttons {
                let hovered = r.hovered == Some(*button);
                let pressed = r.pressed == Some(*button);
                let rc = rect(*rc);
                if hovered || pressed {
                    let alpha = if pressed { 0.18 } else { 0.10 };
                    let hb =
                        dc.CreateSolidColorBrush(&color_rgba(ink.0, ink.1, ink.2, alpha), None)?;
                    let radius = ((rc.right - rc.left).min(rc.bottom - rc.top) * 0.5).max(1.0);
                    dc.FillRoundedRectangle(&rounded(rc, radius), &hb);
                }
                draw_text(&button.label(), &fmt_button, rc, &p_brush);
            }
            dc.SetTransform(&prev);
            Ok(())
        })
    }

    /// Rich expanded Dynamic Island card: localized title, bold headline metric, subtitle,
    /// up to four stat rows with rounded progress bars and up to three quick actions plus
    /// an "open full flyout" button. Geometry comes from `IslandDetailLayout` so the
    /// island's hit testing always matches what is drawn.
    pub fn create_island_detail_surface(
        &self,
        r: &IslandDetailRender<'_>,
    ) -> Result<IDCompositionSurface> {
        let pal = design::active_palette(r.is_dark);
        let dpi = r.dpi.max(0.5);
        let layout = r.layout;
        let (pl, pt, pr, pb) = layout.panel;
        let panel_w = (pr - pl).max(1.0);
        let panel_h = (pb - pt).max(1.0);
        let w_px = (panel_w * dpi).ceil().max(1.0) as u32;
        let h_px = (panel_h * dpi).ceil().max(1.0) as u32;
        let ink = if r.is_dark {
            (0xff_u8, 0xff_u8, 0xff_u8)
        } else {
            (0x00_u8, 0x00_u8, 0x00_u8)
        };
        let fmt_title = self.cached_text_format(design::fonts::scaled_size(11.0), true, 1)?;
        let fmt_headline = self.cached_text_format(design::fonts::scaled_size(20.0), true, 1)?;
        let fmt_sub = self.cached_text_format(design::fonts::scaled_size(11.0), false, 1)?;
        let fmt_label = self.cached_text_format(design::fonts::scaled_size(11.0), false, 1)?;
        let fmt_value = self.cached_text_format(design::fonts::scaled_size(11.0), true, 2)?;
        let fmt_button = self.cached_text_format(design::fonts::scaled_size(11.0), true, 0)?;
        let accent = pal.widget_accent;

        self.draw_surface(w_px, h_px, |dc, _w, _h| unsafe {
            let prev = set_dpi_transform(dc, dpi);
            // Island-local rect -> panel-local rect.
            let local = |rect: (f32, f32, f32, f32)| D2D_RECT_F {
                left: rect.0 - pl,
                top: rect.1 - pt,
                right: rect.2 - pl,
                bottom: rect.3 - pt,
            };
            let rounded = |rect: D2D_RECT_F, radius: f32| D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            let _ = (panel_w, panel_h);

            let p_brush = dc.CreateSolidColorBrush(
                &color_rgba(
                    pal.text_primary.0,
                    pal.text_primary.1,
                    pal.text_primary.2,
                    0.98,
                ),
                None,
            )?;
            let s_brush = dc.CreateSolidColorBrush(
                &color_rgba(
                    pal.text_secondary.0,
                    pal.text_secondary.1,
                    pal.text_secondary.2,
                    0.92,
                ),
                None,
            )?;
            let draw_text =
                |text: &str,
                 fmt: &IDWriteTextFormat,
                 rect: D2D_RECT_F,
                 brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush| {
                    if text.is_empty() {
                        return;
                    }
                    let wtxt: Vec<u16> = text.encode_utf16().collect();
                    if let Ok(text_layout) = self.dwrite_factory.CreateTextLayout(
                        &wtxt,
                        fmt,
                        (rect.right - rect.left).max(1.0),
                        (rect.bottom - rect.top).max(1.0),
                    ) {
                        dc.DrawTextLayout(
                            Vector2 {
                                X: rect.left,
                                Y: rect.top,
                            },
                            &text_layout,
                            brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                        );
                    }
                };

            if let (Some(stats), Some(stats_layout)) = (r.stats, layout.notch_stats.as_ref()) {
                let fmt_metric_label =
                    self.cached_text_format(design::fonts::scaled_size(12.0), false, 1)?;
                let fmt_metric_value =
                    self.cached_text_format(design::fonts::scaled_size(22.0), true, 1)?;
                let fmt_process_name =
                    self.cached_text_format(design::fonts::scaled_size(13.0), false, 1)?;
                let fmt_process_value =
                    self.cached_text_format(design::fonts::scaled_size(12.0), true, 2)?;
                let tile_brush = dc.CreateSolidColorBrush(
                    &color_rgba(pal.elevated.0, pal.elevated.1, pal.elevated.2, 0.96),
                    None,
                )?;
                let track_brush = dc.CreateSolidColorBrush(
                    &color_rgba(pal.hover.0, pal.hover.1, pal.hover.2, 0.92),
                    None,
                )?;

                for (metric, metric_layout) in stats.metrics.iter().zip(&stats_layout.metrics) {
                    let tile = local(metric_layout.tile);
                    dc.FillRoundedRectangle(&rounded(tile, 8.0), &tile_brush);
                    draw_text(
                        &metric.label,
                        &fmt_metric_label,
                        local(metric_layout.label),
                        &s_brush,
                    );
                    draw_text(
                        &metric.value,
                        &fmt_metric_value,
                        local(metric_layout.value),
                        &p_brush,
                    );
                    if let Some(bar_rect) = metric_layout.bar {
                        let bar = local(bar_rect);
                        let radius = ((bar.bottom - bar.top) * 0.5).max(1.0);
                        dc.FillRoundedRectangle(&rounded(bar, radius), &track_brush);
                        if let Some(ratio) = metric.ratio.filter(|value| value.is_finite()) {
                            let color = match metric.kind {
                                crate::widgets::IslandStatsMetricKind::Cpu
                                | crate::widgets::IslandStatsMetricKind::Gpu => pal.widget_blue,
                                crate::widgets::IslandStatsMetricKind::Memory => pal.widget_accent,
                                crate::widgets::IslandStatsMetricKind::GpuTemperature => {
                                    pal.widget_accent
                                }
                            };
                            let fill_width = (bar.right - bar.left) * ratio.clamp(0.0, 1.0);
                            if fill_width >= 1.0 {
                                let fill = dc.CreateSolidColorBrush(
                                    &color_rgba(color.0, color.1, color.2, 0.96),
                                    None,
                                )?;
                                dc.FillRoundedRectangle(
                                    &rounded(
                                        D2D_RECT_F {
                                            right: (bar.left + fill_width).min(bar.right),
                                            ..bar
                                        },
                                        radius,
                                    ),
                                    &fill,
                                );
                            }
                        }
                    }
                }

                draw_text(
                    &stats.processes_title,
                    &fmt_metric_label,
                    local(stats_layout.processes_title),
                    &s_brush,
                );
                draw_text(
                    &stats.process_memory_label,
                    &fmt_metric_label,
                    local(stats_layout.process_memory_label),
                    &s_brush,
                );
                if let crate::widgets::IslandStatsProcesses::Ready(processes) = &stats.processes {
                    for (process, process_layout) in
                        processes.iter().zip(&stats_layout.processes)
                    {
                        draw_text(
                            &process.name,
                            &fmt_process_name,
                            local(process_layout.name),
                            &p_brush,
                        );
                        draw_text(
                            &process.value,
                            &fmt_process_value,
                            local(process_layout.value),
                            &p_brush,
                        );
                        let bar = local(process_layout.bar);
                        let radius = ((bar.bottom - bar.top) * 0.5).max(1.0);
                        dc.FillRoundedRectangle(&rounded(bar, radius), &track_brush);
                        if let Some(ratio) = process.ratio.filter(|value| value.is_finite()) {
                            let fill_width = (bar.right - bar.left) * ratio.clamp(0.0, 1.0);
                            if fill_width >= 1.0 {
                                let fill = dc.CreateSolidColorBrush(
                                    &color_rgba(pal.widget_blue.0, pal.widget_blue.1, pal.widget_blue.2, 0.96),
                                    None,
                                )?;
                                dc.FillRoundedRectangle(
                                    &rounded(
                                        D2D_RECT_F {
                                            right: (bar.left + fill_width).min(bar.right),
                                            ..bar
                                        },
                                        radius,
                                    ),
                                    &fill,
                                );
                            }
                        }
                    }
                } else if let Some(message) = stats.process_status_message.as_deref() {
                    draw_text(
                        message,
                        &fmt_process_name,
                        local(stats_layout.empty_message),
                        &s_brush,
                    );
                }

                if let Some(thumb) = stats_layout.scroll_thumb {
                    let thumb = local(thumb);
                    let brush = dc.CreateSolidColorBrush(
                        &color_rgba(pal.border_rgb.0, pal.border_rgb.1, pal.border_rgb.2, 0.92),
                        None,
                    )?;
                    dc.FillRoundedRectangle(&rounded(thumb, 1.5), &brush);
                }
                dc.SetTransform(&prev);
                return Ok(());
            }

            if let (Some(media), Some(media_layout)) = (r.media, layout.media.as_ref()) {
                // 1. Left rounded album artwork (SMTC cover pixels or cached art file).
                let art_rc = local(media_layout.artwork);
                let art_rr = rounded(art_rc, 12.0);
                let decoded_cover = media.cover_pixels.clone().or_else(|| {
                    media.cover_path.as_ref().and_then(|path| {
                        crate::widgets::widget_icons::load_bgra(std::path::Path::new(path))
                    })
                });
                let mut drew_cover = false;
                if let Some(decoded) = decoded_cover {
                    let (bw, bh, pixels) = &*decoded;
                    let props = D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        ..Default::default()
                    };
                    if let Some(pitch) = bgra_upload_pitch(*bw, *bh, pixels.len())
                        && let Ok(bitmap) = dc.CreateBitmap(
                            D2D_SIZE_U {
                                width: *bw,
                                height: *bh,
                            },
                            Some(pixels.as_ptr().cast()),
                            pitch,
                            &props,
                        )
                    {
                        let mask: windows::Win32::Graphics::Direct2D::ID2D1Geometry = self
                            .d2d_factory
                            .CreateRoundedRectangleGeometry(&art_rr)?
                            .into();
                        let lp = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
                            contentBounds: art_rc,
                            geometricMask: std::mem::ManuallyDrop::new(Some(mask)),
                            maskAntialiasMode:
                                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            maskTransform: Matrix3x2::identity(),
                            opacity: 1.0,
                            opacityBrush: std::mem::ManuallyDrop::new(None),
                            layerOptions:
                                windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
                        };
                        let _layer = DrawingLayer::push(dc, lp);
                        dc.DrawBitmap(
                            &bitmap,
                            Some(&art_rc),
                            1.0,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            None,
                            None,
                        );
                        drop(_layer);
                        drew_cover = true;
                    }
                }
                if !drew_cover {
                    let fallback = dc.CreateSolidColorBrush(
                        &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.10 } else { 0.08 }),
                        None,
                    )?;
                    dc.FillRoundedRectangle(&art_rr, &fallback);
                    draw_fluent_str_d2d(
                        self,
                        dc,
                        "\u{E8D6}",
                        art_rc,
                        28.0,
                        pal.text_secondary,
                        0.85,
                    )?;
                }

                // 2. Right-side track title and artist.
                let fmt_media_title =
                    self.cached_text_format(design::fonts::scaled_size(14.5), true, 1)?;
                let fmt_media_sub =
                    self.cached_text_format(design::fonts::scaled_size(11.5), false, 1)?;
                draw_text(
                    &r.spec.headline,
                    &fmt_media_title,
                    local(layout.headline),
                    &p_brush,
                );
                draw_text(
                    &r.spec.subtitle,
                    &fmt_media_sub,
                    local(layout.subtitle),
                    &s_brush,
                );

                // 3. Right-side flat icon transport controls (Prev / Play-Pause / Next).
                for (idx, rect) in layout.buttons.iter().enumerate() {
                    let hovered = r.hovered_button == Some(idx);
                    let pressed = r.pressed_button == Some(idx);
                    let rc = local(*rect);
                    let is_play = idx == 1;
                    let glyph = match idx {
                        0 => "\u{E892}",
                        1 if media.playing => "\u{E769}",
                        1 => "\u{E768}",
                        _ => "\u{E893}",
                    };
                    let btn_radius = ((rc.bottom - rc.top) * 0.5).max(8.0);
                    let (fill_alpha, glyph_color, glyph_alpha, glyph_size) = if is_play {
                        let a = if pressed {
                            0.78
                        } else if hovered {
                            1.0
                        } else {
                            0.90
                        };
                        (a, (0xff_u8, 0xff_u8, 0xff_u8), 0.98, 16.0)
                    } else {
                        let a = match (pressed, hovered, r.is_dark) {
                            (true, _, true) => 0.24,
                            (true, _, false) => 0.17,
                            (false, true, true) => 0.16,
                            (false, true, false) => 0.11,
                            (false, false, true) => 0.08,
                            (false, false, false) => 0.06,
                        };
                        (
                            a,
                            pal.text_primary,
                            if hovered || pressed { 1.0 } else { 0.90 },
                            15.5,
                        )
                    };
                    if fill_alpha > 0.0 {
                        let fill_color = if is_play {
                            color_rgba(accent.0, accent.1, accent.2, fill_alpha)
                        } else {
                            color_rgba(ink.0, ink.1, ink.2, fill_alpha)
                        };
                        let fill_brush = dc.CreateSolidColorBrush(&fill_color, None)?;
                        dc.FillRoundedRectangle(&rounded(rc, btn_radius), &fill_brush);
                    }
                    // Optically center the play triangle inside its circular button.
                    let glyph_rc = if is_play && !media.playing {
                        D2D_RECT_F {
                            left: rc.left + 1.5,
                            right: rc.right + 1.5,
                            ..rc
                        }
                    } else {
                        rc
                    };
                    draw_fluent_str_d2d(
                        self,
                        dc,
                        glyph,
                        glyph_rc,
                        glyph_size,
                        glyph_color,
                        glyph_alpha,
                    )?;
                }

                // 4. Bottom full-width timeline with elapsed and total times.
                let fmt_time_l =
                    self.cached_text_format(design::fonts::scaled_size(11.0), false, 1)?;
                let fmt_time_r =
                    self.cached_text_format(design::fonts::scaled_size(11.0), false, 2)?;
                draw_text(
                    &media.position_text,
                    &fmt_time_l,
                    local(media_layout.position_label),
                    &s_brush,
                );
                draw_text(
                    &media.duration_text,
                    &fmt_time_r,
                    local(media_layout.duration_label),
                    &s_brush,
                );
                let track = dc.CreateSolidColorBrush(
                    &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.16 } else { 0.12 }),
                    None,
                )?;
                let bar = local(media_layout.progress_bar);
                let bar_r = ((bar.bottom - bar.top) * 0.5).max(1.5);
                dc.FillRoundedRectangle(&rounded(bar, bar_r), &track);
                if let Some(progress) = media.progress.filter(|p| p.is_finite()) {
                    let ratio = progress.clamp(0.0, 1.0);
                    let fill_w = (bar.right - bar.left) * ratio;
                    if fill_w >= 1.0 {
                        let fill = dc.CreateSolidColorBrush(
                            &color_rgba(accent.0, accent.1, accent.2, 0.95),
                            None,
                        )?;
                        dc.FillRoundedRectangle(
                            &rounded(
                                D2D_RECT_F {
                                    right: (bar.left + fill_w.max(bar_r * 2.0)).min(bar.right),
                                    ..bar
                                },
                                bar_r,
                            ),
                            &fill,
                        );
                    }
                    // Same thumb geometry as the flyout slider: follows the fractional fill,
                    // inset by its radius at both ends, grown on hover (1 s tick repaints it).
                    let width = bar.right - bar.left;
                    let radius = crate::widgets::media_ext::island_slider_thumb_radius(
                        if media.hovered { 1.0 } else { 0.0 },
                    );
                    let thumb_cx = if width <= radius * 2.0 {
                        bar.left + width * 0.5
                    } else {
                        bar.left + (width * ratio).clamp(radius, width - radius)
                    };
                    let thumb_cy = (bar.top + bar.bottom) * 0.5;
                    if media.can_seek || media.hovered {
                        if media.hovered {
                            let halo = dc.CreateSolidColorBrush(
                                &color_rgba(accent.0, accent.1, accent.2, 0.24),
                                None,
                            )?;
                            dc.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 {
                                        X: thumb_cx,
                                        Y: thumb_cy,
                                    },
                                    radiusX: radius + 3.0,
                                    radiusY: radius + 3.0,
                                },
                                &halo,
                            );
                        }
                        let core = dc.CreateSolidColorBrush(
                            &color_rgba(accent.0, accent.1, accent.2, 1.0),
                            None,
                        )?;
                        dc.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: Vector2 {
                                    X: thumb_cx,
                                    Y: thumb_cy,
                                },
                                radiusX: radius,
                                radiusY: radius,
                            },
                            &core,
                        );
                    }
                }
                dc.SetTransform(&prev);
                return Ok(());
            }

            if let (Some(prayer), Some(cols)) = (r.prayer, layout.clock.as_ref()) {
                let ink_v = if r.is_dark { 255 } else { 18 };
                let fg = dc.CreateSolidColorBrush(&color_rgba(ink_v, ink_v, ink_v, 1.0), None)?;
                let l = pl + 10.0;
                let c = cols.time_rect.2;
                let q = cols.cal_header.0;
                let right = pr - 10.0;
                let t = pt + 4.0;
                let b = pb - 6.0;
                let measure_w = |text: &str, fmt: &IDWriteTextFormat, h: f32| -> f32 {
                    if text.is_empty() {
                        return 0.0;
                    }
                    let wtxt: Vec<u16> = text.encode_utf16().collect();
                    if let Ok(tl) =
                        self.dwrite_factory
                            .CreateTextLayout(&wtxt, fmt, 400.0, h.max(12.0))
                    {
                        let mut metrics = DWRITE_TEXT_METRICS::default();
                        if tl.GetMetrics(&mut metrics).is_ok() {
                            return metrics.widthIncludingTrailingWhitespace.ceil();
                        }
                    }
                    0.0
                };

                // 1. Left column: next event, dynamic-size local time, countdown pill, city,
                // compact refresh/choose-city action button, current period & accent progress.
                let fmt_next = self.cached_text_format(
                    design::fonts::scaled_size(12.5).min(15.0),
                    true,
                    1,
                )?;
                let time_pt = match r.spec.headline.chars().count() {
                    0..=5 => 25.0,
                    6..=8 => 20.5,
                    _ => 17.5,
                };
                let fmt_time = self.cached_text_format(
                    design::fonts::scaled_size(time_pt).min(27.0),
                    true,
                    1,
                )?;
                let fmt_cd = self.cached_text_format(
                    design::fonts::scaled_size(9.5).min(13.0),
                    true,
                    0,
                )?;
                let fmt_city = self.cached_text_format(
                    design::fonts::scaled_size(11.5).min(14.5),
                    false,
                    1,
                )?;
                let fmt_cur = self.cached_text_format(
                    design::fonts::scaled_size(10.0).min(12.5),
                    false,
                    1,
                )?;

                draw_text(&r.spec.subtitle, &fmt_next, local((l, t + 3.0, c, t + 23.0)), &fg);
                draw_text(&r.spec.headline, &fmt_time, local((l, t + 24.0, c, t + 59.0)), &fg);

                let pill_fill = dc.CreateSolidColorBrush(
                    &color_rgba(ink_v, ink_v, ink_v, if r.is_dark { 0.08 } else { 0.06 }),
                    None,
                )?;
                if !prayer.countdown.is_empty() {
                    let cd_w = (measure_w(&prayer.countdown, &fmt_cd, 18.0) + 12.0)
                        .min((c - l).max(24.0));
                    let cd_rc = local((l, t + 63.0, l + cd_w, t + 81.0));
                    dc.FillRoundedRectangle(&rounded(cd_rc, 6.0), &pill_fill);
                    draw_text(&prayer.countdown, &fmt_cd, cd_rc, &fg);
                }

                let city_bottom = (t + 105.0).min(b - 53.0);
                if city_bottom > t + 88.0 {
                    draw_text(
                        &prayer.city,
                        &fmt_city,
                        local((l, t + 86.0, c, city_bottom)),
                        &fg,
                    );
                }

                if let Some(&btn_rect) = layout.buttons.first() {
                    let brc = local(btn_rect);
                    let hovered = r.hovered_button == Some(0);
                    let pressed = r.pressed_button == Some(0);
                    let bg_alpha = if pressed {
                        if r.is_dark { 0.22 } else { 0.16 }
                    } else if hovered {
                        if r.is_dark { 0.14 } else { 0.10 }
                    } else if r.is_dark {
                        0.07
                    } else {
                        0.06
                    };
                    let btn_bg = dc.CreateSolidColorBrush(
                        &color_rgba(ink_v, ink_v, ink_v, bg_alpha),
                        None,
                    )?;
                    let btn_r = ((brc.right - brc.left).min(brc.bottom - brc.top) * 0.5).max(4.0);
                    dc.FillRoundedRectangle(&rounded(brc, btn_r), &btn_bg);
                    let glyph = if prayer.configured {
                        "\u{E72C}"
                    } else {
                        "\u{E713}"
                    };
                    draw_fluent_str_d2d(
                        self,
                        dc,
                        glyph,
                        brc,
                        11.5,
                        (ink_v, ink_v, ink_v),
                        1.0,
                    )?;
                }

                draw_text(&prayer.current, &fmt_cur, local(cols.progress_label), &fg);
                if let Some(ratio) = prayer.progress {
                    let track = dc.CreateSolidColorBrush(
                        &color_rgba(ink_v, ink_v, ink_v, if r.is_dark { 0.16 } else { 0.12 }),
                        None,
                    )?;
                    let bar = local(cols.progress_bar);
                    let bar_r = ((bar.bottom - bar.top) * 0.5).max(1.5);
                    dc.FillRoundedRectangle(&rounded(bar, bar_r), &track);
                    let fill_w = (bar.right - bar.left) * ratio.clamp(0.0, 1.0);
                    if fill_w >= 1.0 {
                        let fill = dc.CreateSolidColorBrush(
                            &color_rgba(prayer.accent.0, prayer.accent.1, prayer.accent.2, 0.95),
                            None,
                        )?;
                        dc.PushAxisAlignedClip(
                            &bar,
                            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                        dc.FillRoundedRectangle(
                            &rounded(
                                D2D_RECT_F {
                                    right: (bar.left + fill_w.max(bar_r * 2.0)).min(bar.right),
                                    ..bar
                                },
                                bar_r,
                            ),
                            &fill,
                        );
                        dc.PopAxisAlignedClip();
                    }
                }

                // 2. Vertical separator and right column six-event schedule.
                if !r.spec.rows.is_empty() {
                    let div_brush = dc.CreateSolidColorBrush(
                        &color_rgba(ink_v, ink_v, ink_v, if r.is_dark { 0.10 } else { 0.08 }),
                        None,
                    )?;
                    let dx = cols.divider_x - pl;
                    dc.DrawLine(
                        Vector2 {
                            X: dx,
                            Y: (t + 6.0) - pt,
                        },
                        Vector2 {
                            X: dx,
                            Y: (b - 4.0).max(t + 16.0) - pt,
                        },
                        &div_brush,
                        1.0,
                        None,
                    );

                    let fmt_hdr = self.cached_text_format(
                        design::fonts::scaled_size(11.0).min(14.0),
                        true,
                        1,
                    )?;
                    draw_text(&prayer.day, &fmt_hdr, local((q, t + 1.0, right, t + 25.0)), &fg);
                    let rule_y = (t + 26.0) - pt;
                    dc.DrawLine(
                        Vector2 { X: q - pl, Y: rule_y },
                        Vector2 { X: right - pl, Y: rule_y },
                        &div_brush,
                        1.0,
                        None,
                    );

                    let pitch = ((b - t - 29.0) / 6.0).max(12.0);
                    let name_em = design::fonts::scaled_size(11.5)
                        .min(((pitch - 4.0) / 1.35).max(8.0));
                    let time_em = design::fonts::scaled_size(10.5)
                        .min(((pitch - 4.0) / 1.35).max(8.0));
                    let fmt_name = self.cached_text_format(name_em, false, 1)?;
                    let fmt_val = self.cached_text_format(time_em, false, 2)?;
                    let fmt_val_b = self.cached_text_format(time_em, true, 2)?;
                    let widest_time = r
                        .spec
                        .rows
                        .iter()
                        .map(|row| measure_w(&row.value, &fmt_val_b, pitch))
                        .fold(0.0f32, f32::max);
                    let time_col_left = (right - 6.0 - widest_time).max(q + 36.0);
                    let name_col_right = (time_col_left - 8.0).max(q + 18.0);
                    let cur_tick_brush = dc.CreateSolidColorBrush(
                        &color_rgba(prayer.accent.0, prayer.accent.1, prayer.accent.2, 0.95),
                        None,
                    )?;

                    for (i, row) in r.spec.rows.iter().take(6).enumerate() {
                        let y = t + 29.0 + i as f32 * pitch;
                        if prayer.next_row == Some(i) {
                            dc.FillRoundedRectangle(
                                &rounded(local((q, y, right, y + pitch)), 5.0),
                                &pill_fill,
                            );
                        }
                        if prayer.current_row == Some(i) {
                            let tick_top = y + (pitch - 8.0).max(2.0) * 0.5;
                            let tick_h = 8.0f32.min((pitch - 2.0).max(2.0));
                            dc.FillRoundedRectangle(
                                &rounded(local((q + 1.5, tick_top, q + 3.5, tick_top + tick_h)), 1.0),
                                &cur_tick_brush,
                            );
                        }
                        draw_text(
                            &row.label,
                            &fmt_name,
                            local((q + 6.0, y, name_col_right, y + pitch)),
                            &fg,
                        );
                        let val_fmt = if prayer.next_row == Some(i) {
                            &fmt_val_b
                        } else {
                            &fmt_val
                        };
                        draw_text(
                            &row.value,
                            val_fmt,
                            local((time_col_left, y, right - 6.0, y + pitch)),
                            &fg,
                        );
                    }
                }
                dc.SetTransform(&prev);
                return Ok(());
            }
            if let (Some(clock), Some(clock_layout)) = (r.clock, layout.clock.as_ref()) {
                // 1. Left column: large tabular time, full weekday, full date, timezone +
                // compact settings icon button, and slim day-progress bar.
                let time_pt = match clock.time_text.chars().count() {
                    0..=5 => 25.0,
                    6..=8 => 20.5,
                    _ => 17.5,
                };
                let fmt_time =
                    self.cached_text_format(design::fonts::scaled_size(time_pt), true, 1)?;
                let fmt_weekday =
                    self.cached_text_format(design::fonts::scaled_size(12.5), true, 1)?;
                let fmt_date =
                    self.cached_text_format(design::fonts::scaled_size(11.5), false, 1)?;
                let fmt_meta =
                    self.cached_text_format(design::fonts::scaled_size(10.0), false, 1)?;
                let fmt_meta_b =
                    self.cached_text_format(design::fonts::scaled_size(10.0), true, 1)?;

                draw_text(&clock.time_text, &fmt_time, local(clock_layout.time_rect), &p_brush);
                draw_text(
                    &clock.weekday_text,
                    &fmt_weekday,
                    local(clock_layout.weekday_rect),
                    &p_brush,
                );
                draw_text(&clock.date_text, &fmt_date, local(clock_layout.date_rect), &s_brush);
                draw_text(&clock.tz_label, &fmt_meta_b, local(clock_layout.tz_rect), &s_brush);

                if let Some(&btn_rect) = layout.buttons.first() {
                    let brc = local(btn_rect);
                    let hovered = r.hovered_button == Some(0);
                    let pressed = r.pressed_button == Some(0);
                    let bg_alpha = if pressed {
                        if r.is_dark { 0.22 } else { 0.16 }
                    } else if hovered {
                        if r.is_dark { 0.14 } else { 0.10 }
                    } else if r.is_dark {
                        0.06
                    } else {
                        0.05
                    };
                    let btn_bg = dc.CreateSolidColorBrush(
                        &color_rgba(ink.0, ink.1, ink.2, bg_alpha),
                        None,
                    )?;
                    let btn_r = ((brc.right - brc.left).min(brc.bottom - brc.top) * 0.5).max(4.0);
                    dc.FillRoundedRectangle(&rounded(brc, btn_r), &btn_bg);
                    draw_fluent_str_d2d(
                        self,
                        dc,
                        "\u{E713}",
                        brc,
                        11.5,
                        if hovered || pressed {
                            pal.text_primary
                        } else {
                            pal.text_secondary
                        },
                        if hovered || pressed { 0.96 } else { 0.82 },
                    )?;
                }

                draw_text(
                    &clock.day_progress_text,
                    &fmt_meta,
                    local(clock_layout.progress_label),
                    &s_brush,
                );
                let track = dc.CreateSolidColorBrush(
                    &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.16 } else { 0.12 }),
                    None,
                )?;
                let bar = local(clock_layout.progress_bar);
                let bar_r = ((bar.bottom - bar.top) * 0.5).max(1.5);
                dc.FillRoundedRectangle(&rounded(bar, bar_r), &track);
                let ratio = clock.day_progress.clamp(0.0, 1.0);
                let fill_w = (bar.right - bar.left) * ratio;
                if fill_w >= 1.0 {
                    let fill = dc.CreateSolidColorBrush(
                        &color_rgba(accent.0, accent.1, accent.2, 0.95),
                        None,
                    )?;
                    dc.FillRoundedRectangle(
                        &rounded(
                            D2D_RECT_F {
                                right: (bar.left + fill_w.max(bar_r * 2.0)).min(bar.right),
                                ..bar
                            },
                            bar_r,
                        ),
                        &fill,
                    );
                }

                // 2. Subtle vertical separator between clock summary and mini calendar.
                let div_brush = dc.CreateSolidColorBrush(
                    &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.10 } else { 0.08 }),
                    None,
                )?;
                let dx = clock_layout.divider_x - pl;
                dc.DrawLine(
                    Vector2 {
                        X: dx,
                        Y: clock_layout.divider_top - pt,
                    },
                    Vector2 {
                        X: dx,
                        Y: clock_layout.divider_bottom - pt,
                    },
                    &div_brush,
                    1.0,
                    None,
                );

                // 3. Right column: compact monthly mini calendar.
                let fmt_cal_hdr =
                    self.cached_text_format(design::fonts::scaled_size(11.5), true, 1)?;
                let fmt_cal_dow =
                    self.cached_text_format(design::fonts::scaled_size(9.5), true, 0)?;
                let fmt_cal_day =
                    self.cached_text_format(design::fonts::scaled_size(10.0), false, 0)?;
                let fmt_cal_today =
                    self.cached_text_format(design::fonts::scaled_size(10.0), true, 0)?;

                draw_text(
                    &clock.month_year_label,
                    &fmt_cal_hdr,
                    local(clock_layout.cal_header),
                    &p_brush,
                );

                let dow_rc = local(clock_layout.cal_weekdays);
                let cell_w = ((dow_rc.right - dow_rc.left) / 7.0).max(1.0);
                let dow_brush = dc.CreateSolidColorBrush(
                    &color_rgba(
                        pal.text_secondary.0,
                        pal.text_secondary.1,
                        pal.text_secondary.2,
                        0.72,
                    ),
                    None,
                )?;
                for (col, label) in clock.weekday_headers.iter().enumerate() {
                    let cl = dow_rc.left + col as f32 * cell_w;
                    draw_text(
                        label,
                        &fmt_cal_dow,
                        D2D_RECT_F {
                            left: cl,
                            top: dow_rc.top,
                            right: cl + cell_w,
                            bottom: dow_rc.bottom,
                        },
                        &dow_brush,
                    );
                }

                let grid_rc = local(clock_layout.cal_grid);
                let first_wd = crate::widgets::telemetry::weekday_of(clock.year, clock.month, 1);
                let leading = crate::widgets::telemetry::calendar_leading_blanks(
                    clock.first_day_of_week,
                    first_wd,
                ) as i32;
                let cur_days =
                    crate::widgets::telemetry::days_in_month(clock.year, clock.month) as i32;
                let (prev_y, prev_m) = if clock.month == 1 {
                    (clock.year - 1, 12)
                } else {
                    (clock.year, clock.month - 1)
                };
                let prev_days = crate::widgets::telemetry::days_in_month(prev_y, prev_m) as i32;
                let week_rows = ((leading + cur_days + 6) / 7).clamp(5, 6);
                let cell_h = ((grid_rc.bottom - grid_rc.top) / week_rows as f32).max(1.0);

                let in_month_brush = dc.CreateSolidColorBrush(
                    &color_rgba(
                        pal.text_primary.0,
                        pal.text_primary.1,
                        pal.text_primary.2,
                        0.90,
                    ),
                    None,
                )?;
                let out_month_brush = dc.CreateSolidColorBrush(
                    &color_rgba(
                        pal.text_secondary.0,
                        pal.text_secondary.1,
                        pal.text_secondary.2,
                        0.32,
                    ),
                    None,
                )?;
                let accent_brush = dc.CreateSolidColorBrush(
                    &color_rgba(accent.0, accent.1, accent.2, 0.96),
                    None,
                )?;
                let accent_lum =
                    (0.299 * f32::from(accent.0) + 0.587 * f32::from(accent.1) + 0.114 * f32::from(accent.2))
                        / 255.0;
                let today_fg = if accent_lum >= 0.62 {
                    (0x10_u8, 0x10_u8, 0x12_u8)
                } else {
                    (0xff_u8, 0xff_u8, 0xff_u8)
                };
                let today_text_brush = dc.CreateSolidColorBrush(
                    &color_rgba(today_fg.0, today_fg.1, today_fg.2, 0.98),
                    None,
                )?;

                for cell in 0..(week_rows * 7) {
                    let row = cell / 7;
                    let col = cell % 7;
                    let d_idx = cell - leading + 1;
                    let (day_num, in_month) = if d_idx < 1 {
                        (prev_days + d_idx, false)
                    } else if d_idx > cur_days {
                        (d_idx - cur_days, false)
                    } else {
                        (d_idx, true)
                    };
                    let cl = grid_rc.left + col as f32 * cell_w;
                    let ct = grid_rc.top + row as f32 * cell_h;
                    let cell_rect = D2D_RECT_F {
                        left: cl,
                        top: ct,
                        right: cl + cell_w,
                        bottom: ct + cell_h,
                    };
                    let is_today = in_month && day_num as u32 == clock.today_day;
                    if is_today {
                        let pill_sz = cell_w.min(cell_h).clamp(14.0, 20.0);
                        let cx = (cell_rect.left + cell_rect.right) * 0.5;
                        let cy = (cell_rect.top + cell_rect.bottom) * 0.5;
                        let pill = D2D_RECT_F {
                            left: cx - pill_sz * 0.5,
                            top: cy - pill_sz * 0.5,
                            right: cx + pill_sz * 0.5,
                            bottom: cy + pill_sz * 0.5,
                        };
                        dc.FillRoundedRectangle(&rounded(pill, pill_sz * 0.5), &accent_brush);
                        draw_text(
                            &day_num.to_string(),
                            &fmt_cal_today,
                            cell_rect,
                            &today_text_brush,
                        );
                    } else {
                        draw_text(
                            &day_num.to_string(),
                            &fmt_cal_day,
                            cell_rect,
                            if in_month {
                                &in_month_brush
                            } else {
                                &out_month_brush
                            },
                        );
                    }
                }

                dc.SetTransform(&prev);
                return Ok(());
            }

            if let (Some(weather), Some(w_layout)) = (r.weather, layout.weather.as_ref()) {
                let weather_visual = |kind: crate::widgets::WeatherKind| -> (&'static str, Rgb) {
                    match kind {
                        crate::widgets::WeatherKind::Clear => ("\u{E706}", (0xfb, 0xbf, 0x24)),
                        crate::widgets::WeatherKind::Cloudy => ("\u{E753}", (0xcb, 0xd5, 0xe1)),
                        crate::widgets::WeatherKind::Rain => ("\u{EB42}", (0x38, 0xbd, 0xf8)),
                        crate::widgets::WeatherKind::Snow => ("\u{E9CA}", (0xba, 0xe6, 0xfd)),
                        crate::widgets::WeatherKind::Storm => ("\u{E945}", (0xa5, 0xb4, 0xfc)),
                    }
                };
                let bar_endpoints = |kind: crate::widgets::WeatherKind| -> (Rgb, Rgb) {
                    match kind {
                        crate::widgets::WeatherKind::Clear => ((0xfb, 0xbf, 0x24), (0xf9, 0x73, 0x16)),
                        crate::widgets::WeatherKind::Cloudy => ((0x94, 0xa3, 0xb8), (0xcb, 0xd5, 0xe1)),
                        crate::widgets::WeatherKind::Rain => ((0x38, 0xbd, 0xf8), (0x81, 0x8c, 0xf8)),
                        crate::widgets::WeatherKind::Snow => ((0xba, 0xe6, 0xfd), (0x60, 0xa5, 0xfa)),
                        crate::widgets::WeatherKind::Storm => ((0x81, 0x8c, 0xf8), (0xc0, 0x84, 0xfc)),
                    }
                };

                // 1. Left column: hero icon + temperature, city, condition, metric pills, refresh icon.
                let (hero_glyph, hero_col) = weather_visual(weather.kind);
                draw_fluent_str_d2d(
                    self,
                    dc,
                    hero_glyph,
                    local(w_layout.hero_icon),
                    28.0,
                    if weather.available {
                        hero_col
                    } else {
                        pal.text_secondary
                    },
                    if weather.available { 0.98 } else { 0.72 },
                )?;
                let fmt_temp =
                    self.cached_text_format(design::fonts::scaled_size(27.0), true, 1)?;
                let fmt_city =
                    self.cached_text_format(design::fonts::scaled_size(13.0), true, 1)?;
                let fmt_cond =
                    self.cached_text_format(design::fonts::scaled_size(11.5), false, 1)?;
                let fmt_pill =
                    self.cached_text_format(design::fonts::scaled_size(9.5), true, 0)?;

                draw_text(
                    &weather.temp_text,
                    &fmt_temp,
                    local(w_layout.hero_temp),
                    &p_brush,
                );
                draw_text(
                    &weather.city_text,
                    &fmt_city,
                    local(w_layout.city_rect),
                    &p_brush,
                );
                draw_text(
                    &weather.condition_text,
                    &fmt_cond,
                    local(w_layout.cond_rect),
                    &s_brush,
                );

                // Compact rounded metric pills (up to 3 pills wrapped cleanly in 2 rows).
                let pills = [
                    weather.feels_like_pill.as_str(),
                    weather.humidity_pill.as_str(),
                    weather.wind_pill.as_str(),
                ];
                let pills_rc = local(w_layout.pills_rect);
                let pill_bg = dc.CreateSolidColorBrush(
                    &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.08 } else { 0.06 }),
                    None,
                )?;
                let pill_h = 18.0_f32;
                let pill_gap = 5.0_f32;
                let mut px = pills_rc.left;
                let mut py = pills_rc.top;
                for text in pills {
                    if text.is_empty() {
                        continue;
                    }
                    let wtxt: Vec<u16> = text.encode_utf16().collect();
                    let text_w = self
                        .dwrite_factory
                        .CreateTextLayout(&wtxt, &fmt_pill, 160.0, pill_h)
                        .ok()
                        .and_then(|tl| {
                            let mut metrics = DWRITE_TEXT_METRICS::default();
                            tl.GetMetrics(&mut metrics).ok().map(|()| metrics.width)
                        })
                        .unwrap_or(44.0);
                    let pw = (text_w + 12.0).min(pills_rc.right - pills_rc.left);
                    if px > pills_rc.left && px + pw > pills_rc.right + 0.5 {
                        px = pills_rc.left;
                        py += pill_h + 4.0;
                    }
                    if py + pill_h > pills_rc.bottom + 2.0 {
                        break;
                    }
                    let prc = D2D_RECT_F {
                        left: px,
                        top: py,
                        right: (px + pw).min(pills_rc.right),
                        bottom: py + pill_h,
                    };
                    dc.FillRoundedRectangle(&rounded(prc, 6.0), &pill_bg);
                    draw_text(text, &fmt_pill, prc, &s_brush);
                    px += pw + pill_gap;
                }

                // Circular refresh button (`buttons[0]` -> ("weather", "refresh")).
                if let Some(&btn_rect) = layout.buttons.first() {
                    let brc = local(btn_rect);
                    let hovered = r.hovered_button == Some(0);
                    let pressed = r.pressed_button == Some(0);
                    let bg_alpha = if pressed {
                        if r.is_dark { 0.22 } else { 0.16 }
                    } else if hovered {
                        if r.is_dark { 0.14 } else { 0.10 }
                    } else if r.is_dark {
                        0.07
                    } else {
                        0.06
                    };
                    let btn_bg = dc.CreateSolidColorBrush(
                        &color_rgba(ink.0, ink.1, ink.2, bg_alpha),
                        None,
                    )?;
                    let btn_r = ((brc.right - brc.left).min(brc.bottom - brc.top) * 0.5).max(4.0);
                    dc.FillRoundedRectangle(&rounded(brc, btn_r), &btn_bg);
                    draw_fluent_str_d2d(
                        self,
                        dc,
                        "\u{E72C}",
                        brc,
                        11.5,
                        if hovered || pressed {
                            pal.text_primary
                        } else {
                            pal.text_secondary
                        },
                        if hovered || pressed { 0.96 } else { 0.84 },
                    )?;
                }

                // 2. Vertical separator.
                let div_brush = dc.CreateSolidColorBrush(
                    &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.10 } else { 0.08 }),
                    None,
                )?;
                let dx = w_layout.divider_x - pl;
                dc.DrawLine(
                    Vector2 {
                        X: dx,
                        Y: w_layout.divider_top - pt,
                    },
                    Vector2 {
                        X: dx,
                        Y: w_layout.divider_bottom - pt,
                    },
                    &div_brush,
                    1.0,
                    None,
                );

                // 3. Right column: 3-day thermal-bar forecast.
                let fmt_hdr_l =
                    self.cached_text_format(design::fonts::scaled_size(11.0), true, 1)?;
                let fmt_hdr_r =
                    self.cached_text_format(design::fonts::scaled_size(11.0), true, 2)?;
                let fmt_day =
                    self.cached_text_format(design::fonts::scaled_size(11.5), true, 1)?;
                let fmt_lo =
                    self.cached_text_format(design::fonts::scaled_size(10.5), false, 2)?;
                let fmt_hi =
                    self.cached_text_format(design::fonts::scaled_size(10.5), true, 1)?;

                draw_text(
                    &weather.forecast_title,
                    &fmt_hdr_l,
                    local(w_layout.forecast_title),
                    &s_brush,
                );
                draw_text(
                    &weather.today_range_text,
                    &fmt_hdr_r,
                    local(w_layout.forecast_today_range),
                    &s_brush,
                );
                let sep_y = w_layout.forecast_sep_y - pt;
                let hdr_l = w_layout.forecast_title.0 - pl;
                let hdr_r = w_layout.forecast_today_range.2 - pl;
                dc.DrawLine(
                    Vector2 { X: hdr_l, Y: sep_y },
                    Vector2 { X: hdr_r, Y: sep_y },
                    &div_brush,
                    1.0,
                    None,
                );

                let track_brush = dc.CreateSolidColorBrush(
                    &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.16 } else { 0.12 }),
                    None,
                )?;
                let (bar_c0, bar_c1) = bar_endpoints(weather.kind);
                for (row, r_rect) in weather.forecast.iter().zip(w_layout.forecast_rows.iter()) {
                    let rc = local(*r_rect);
                    let row_w = (rc.right - rc.left).max(60.0);
                    let day_r = rc.left + 38.0;
                    let icon_l = day_r + 2.0;
                    let icon_r = icon_l + 20.0;
                    let lo_l = icon_r + 4.0;
                    let lo_r = lo_l + 28.0;
                    let hi_w = 28.0;
                    let hi_l = (rc.right - hi_w).max(lo_r + 24.0);
                    let bar_l = lo_r + 7.0;
                    let bar_r = (hi_l - 7.0).max(bar_l + 12.0);
                    let bar_cy = (rc.top + rc.bottom) * 0.5;
                    let _ = row_w;

                    draw_text(
                        &row.day,
                        &fmt_day,
                        D2D_RECT_F {
                            left: rc.left,
                            top: rc.top,
                            right: day_r,
                            bottom: rc.bottom,
                        },
                        &p_brush,
                    );
                    let (fglyph, fcol) = weather_visual(row.kind);
                    draw_fluent_str_d2d(
                        self,
                        dc,
                        fglyph,
                        D2D_RECT_F {
                            left: icon_l,
                            top: rc.top,
                            right: icon_r,
                            bottom: rc.bottom,
                        },
                        14.0,
                        fcol,
                        0.96,
                    )?;
                    draw_text(
                        &row.low_text,
                        &fmt_lo,
                        D2D_RECT_F {
                            left: lo_l,
                            top: rc.top,
                            right: lo_r,
                            bottom: rc.bottom,
                        },
                        &s_brush,
                    );
                    draw_text(
                        &row.high_text,
                        &fmt_hi,
                        D2D_RECT_F {
                            left: hi_l,
                            top: rc.top,
                            right: rc.right,
                            bottom: rc.bottom,
                        },
                        &p_brush,
                    );

                    let track_rc = D2D_RECT_F {
                        left: bar_l,
                        top: bar_cy - 2.5,
                        right: bar_r,
                        bottom: bar_cy + 2.5,
                    };
                    dc.FillRoundedRectangle(&rounded(track_rc, 2.5), &track_brush);

                    let span_w = (bar_r - bar_l).max(1.0);
                    let s0 = row.bar_start.clamp(0.0, 0.9);
                    let s1 = row.bar_end.clamp((s0 + 0.18).min(1.0), 1.0);
                    let fill_rc = D2D_RECT_F {
                        left: bar_l + span_w * s0,
                        top: track_rc.top,
                        right: bar_l + span_w * s1,
                        bottom: track_rc.bottom,
                    };
                    let stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: color_rgba(bar_c0.0, bar_c0.1, bar_c0.2, 0.95),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: color_rgba(bar_c1.0, bar_c1.1, bar_c1.2, 0.95),
                        },
                    ];
                    if let Ok(stop_col) = dc.CreateGradientStopCollection(
                        &stops,
                        D2D1_COLOR_SPACE_SRGB,
                        D2D1_COLOR_SPACE_SRGB,
                        D2D1_BUFFER_PRECISION_8BPC_UNORM,
                        D2D1_EXTEND_MODE_CLAMP,
                        D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
                    ) && let Ok(grad_brush) = dc.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: Vector2 {
                                X: fill_rc.left,
                                Y: bar_cy,
                            },
                            endPoint: Vector2 {
                                X: fill_rc.right,
                                Y: bar_cy,
                            },
                        },
                        None,
                        &stop_col,
                    ) {
                        dc.FillRoundedRectangle(&rounded(fill_rc, 2.5), &grad_brush);
                    }
                }

                dc.SetTransform(&prev);
                return Ok(());
            }

            draw_text(&r.spec.title, &fmt_title, local(layout.title), &s_brush);
            draw_text(
                &r.spec.headline,
                &fmt_headline,
                local(layout.headline),
                &p_brush,
            );
            draw_text(&r.spec.subtitle, &fmt_sub, local(layout.subtitle), &s_brush);

            let track = dc.CreateSolidColorBrush(
                &color_rgba(ink.0, ink.1, ink.2, if r.is_dark { 0.14 } else { 0.10 }),
                None,
            )?;
            for (row, rect) in r.spec.rows.iter().zip(layout.rows.iter()) {
                let rc = local(*rect);
                let text_bottom = if row.progress.is_some() {
                    rc.bottom - 7.0
                } else {
                    rc.bottom
                };
                draw_text(
                    &row.label,
                    &fmt_label,
                    D2D_RECT_F {
                        right: rc.left + (rc.right - rc.left) * 0.58,
                        bottom: text_bottom,
                        ..rc
                    },
                    &s_brush,
                );
                draw_text(
                    &row.value,
                    &fmt_value,
                    D2D_RECT_F {
                        left: rc.left + (rc.right - rc.left) * 0.42,
                        bottom: text_bottom,
                        ..rc
                    },
                    &p_brush,
                );
                if let Some(progress) = row.progress.filter(|p| p.is_finite()) {
                    let ratio = progress.clamp(0.0, 1.0);
                    let bar = D2D_RECT_F {
                        left: rc.left,
                        top: rc.bottom - 5.0,
                        right: rc.right,
                        bottom: rc.bottom - 1.0,
                    };
                    dc.FillRoundedRectangle(&rounded(bar, 2.0), &track);
                    let fill_w = (bar.right - bar.left) * ratio;
                    if fill_w >= 1.0 {
                        let color = if ratio >= 0.9 {
                            pal.danger
                        } else if ratio >= 0.75 {
                            pal.warning
                        } else {
                            accent
                        };
                        let fill = dc.CreateSolidColorBrush(
                            &color_rgba(color.0, color.1, color.2, 0.95),
                            None,
                        )?;
                        dc.FillRoundedRectangle(
                            &rounded(
                                D2D_RECT_F {
                                    right: bar.left + fill_w.max(4.0),
                                    ..bar
                                },
                                2.0,
                            ),
                            &fill,
                        );
                    }
                }
            }

            for (idx, rect) in layout.buttons.iter().enumerate() {
                let (label, primary) = match r.spec.actions.get(idx) {
                    Some(action) => (action.label.as_str(), action.primary),
                    None => (r.open_full_label, false),
                };
                let hovered = r.hovered_button == Some(idx);
                let pressed = r.pressed_button == Some(idx);
                let rc = local(*rect);
                let (fill, text_brush) = if primary {
                    let alpha = if pressed {
                        0.78
                    } else if hovered {
                        1.0
                    } else {
                        0.90
                    };
                    let white =
                        dc.CreateSolidColorBrush(&color_rgba(0xff, 0xff, 0xff, 0.98), None)?;
                    (color_rgba(accent.0, accent.1, accent.2, alpha), white)
                } else {
                    let alpha = match (pressed, hovered, r.is_dark) {
                        (true, _, true) => 0.20,
                        (true, _, false) => 0.15,
                        (false, true, true) => 0.14,
                        (false, true, false) => 0.10,
                        (false, false, true) => 0.08,
                        (false, false, false) => 0.06,
                    };
                    (color_rgba(ink.0, ink.1, ink.2, alpha), p_brush.clone())
                };
                let fill_brush = dc.CreateSolidColorBrush(&fill, None)?;
                dc.FillRoundedRectangle(&rounded(rc, 8.0), &fill_brush);
                draw_text(
                    label,
                    &fmt_button,
                    D2D_RECT_F {
                        left: rc.left + 6.0,
                        right: rc.right - 6.0,
                        ..rc
                    },
                    &text_brush,
                );
            }
            dc.SetTransform(&prev);
            Ok(())
        })
    }
}
