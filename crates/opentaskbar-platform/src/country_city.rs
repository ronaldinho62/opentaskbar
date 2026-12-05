//! Country/city catalogue and weather helpers (`CountryCityService.cs`, `CountryFlag.cs`,
//! `WeatherService.cs` parity).
//!
//! - `countries()` / `cities(country)` — full ISO 3166-1 offline catalogue (all countries) plus
//!   the countriesnow.space API, cached on disk, and all 81 Turkish provinces.
//! - `find_cached_country_for_city()` — reverse lookup over the offline catalogue.
//! - `fetch_cities()` / `fetch_countries()` — live countriesnow.space queries with on-disk
//!   caches under `%LOCALAPPDATA%\OpenTaskbar`. Flag images are bundled as embedded assets.
//! - Weather helpers: language normalisation, `dayCount` clamping (reference keeps 1..7),
//!   `describe()` icon keys for the forecast rows.
// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr, clippy::undocumented_unsafe_blocks)]
// Best-effort filesystem/registration cleanup; failures are intentionally ignored.
#![allow(clippy::let_underscore_must_use, clippy::let_underscore_untyped)]
// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(
    clippy::assigning_clones,
    clippy::map_unwrap_or,
    clippy::semicolon_if_nothing_returned
)]

use std::collections::{HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

/// `(ISO 3166-1 alpha-2 code, display name)` for every country/territory.
///
/// This is the offline fallback for `countries()` and the source of truth for display names
/// (including the names used by the flag assets and persisted `"City, Country"` values).
/// Turkey stays first so an empty country hint still resolves to the previous default.
pub const COUNTRIES: &[(&str, &str)] = &[
    ("TR", "Turkey"),
    ("AF", "Afghanistan"),
    ("AX", "Åland Islands"),
    ("AL", "Albania"),
    ("DZ", "Algeria"),
    ("AS", "American Samoa"),
    ("AD", "Andorra"),
    ("AO", "Angola"),
    ("AI", "Anguilla"),
    ("AQ", "Antarctica"),
    ("AG", "Antigua and Barbuda"),
    ("AR", "Argentina"),
    ("AM", "Armenia"),
    ("AW", "Aruba"),
    ("AU", "Australia"),
    ("AT", "Austria"),
    ("AZ", "Azerbaijan"),
    ("BS", "Bahamas"),
    ("BH", "Bahrain"),
    ("BD", "Bangladesh"),
    ("BB", "Barbados"),
    ("BY", "Belarus"),
    ("BE", "Belgium"),
    ("BZ", "Belize"),
    ("BJ", "Benin"),
    ("BM", "Bermuda"),
    ("BT", "Bhutan"),
    ("BO", "Bolivia"),
    ("BQ", "Bonaire, Sint Eustatius and Saba"),
    ("BA", "Bosnia and Herzegovina"),
    ("BW", "Botswana"),
    ("BV", "Bouvet Island"),
    ("BR", "Brazil"),
    ("IO", "British Indian Ocean Territory"),
    ("BN", "Brunei Darussalam"),
    ("BG", "Bulgaria"),
    ("BF", "Burkina Faso"),
    ("BI", "Burundi"),
    ("CV", "Cabo Verde"),
    ("KH", "Cambodia"),
    ("CM", "Cameroon"),
    ("CA", "Canada"),
    ("KY", "Cayman Islands"),
    ("CF", "Central African Republic"),
    ("TD", "Chad"),
    ("CL", "Chile"),
    ("CN", "China"),
    ("CX", "Christmas Island"),
    ("CC", "Cocos (Keeling) Islands"),
    ("CO", "Colombia"),
    ("KM", "Comoros"),
    ("CG", "Congo"),
    ("CD", "Congo, Democratic Republic of the"),
    ("CK", "Cook Islands"),
    ("CR", "Costa Rica"),
    ("CI", "Côte d'Ivoire"),
    ("HR", "Croatia"),
    ("CU", "Cuba"),
    ("CW", "Curaçao"),
    ("CY", "Cyprus"),
    ("CZ", "Czechia"),
    ("DK", "Denmark"),
    ("DJ", "Djibouti"),
    ("DM", "Dominica"),
    ("DO", "Dominican Republic"),
    ("EC", "Ecuador"),
    ("EG", "Egypt"),
    ("SV", "El Salvador"),
    ("GQ", "Equatorial Guinea"),
    ("ER", "Eritrea"),
    ("EE", "Estonia"),
    ("SZ", "Eswatini"),
    ("ET", "Ethiopia"),
    ("FK", "Falkland Islands (Malvinas)"),
    ("FO", "Faroe Islands"),
    ("FJ", "Fiji"),
    ("FI", "Finland"),
    ("FR", "France"),
    ("GF", "French Guiana"),
    ("PF", "French Polynesia"),
    ("TF", "French Southern Territories"),
    ("GA", "Gabon"),
    ("GM", "Gambia"),
    ("GE", "Georgia"),
    ("DE", "Germany"),
    ("GH", "Ghana"),
    ("GI", "Gibraltar"),
    ("GR", "Greece"),
    ("GL", "Greenland"),
    ("GD", "Grenada"),
    ("GP", "Guadeloupe"),
    ("GU", "Guam"),
    ("GT", "Guatemala"),
    ("GG", "Guernsey"),
    ("GN", "Guinea"),
    ("GW", "Guinea-Bissau"),
    ("GY", "Guyana"),
    ("HT", "Haiti"),
    ("HM", "Heard Island and McDonald Islands"),
    ("VA", "Holy See"),
    ("HN", "Honduras"),
    ("HK", "Hong Kong"),
    ("HU", "Hungary"),
    ("IS", "Iceland"),
    ("IN", "India"),
    ("ID", "Indonesia"),
    ("IR", "Iran"),
    ("IQ", "Iraq"),
    ("IE", "Ireland"),
    ("IM", "Isle of Man"),
    ("IL", "Israel"),
    ("IT", "Italy"),
    ("JM", "Jamaica"),
    ("JP", "Japan"),
    ("JE", "Jersey"),
    ("JO", "Jordan"),
    ("KZ", "Kazakhstan"),
    ("KE", "Kenya"),
    ("KI", "Kiribati"),
    ("KP", "Korea (Democratic People's Republic of)"),
    ("KR", "South Korea"),
    ("KW", "Kuwait"),
    ("KG", "Kyrgyzstan"),
    ("LA", "Lao People's Democratic Republic"),
    ("LV", "Latvia"),
    ("LB", "Lebanon"),
    ("LS", "Lesotho"),
    ("LR", "Liberia"),
    ("LY", "Libya"),
    ("LI", "Liechtenstein"),
    ("LT", "Lithuania"),
    ("LU", "Luxembourg"),
    ("MO", "Macao"),
    ("MG", "Madagascar"),
    ("MW", "Malawi"),
    ("MY", "Malaysia"),
    ("MV", "Maldives"),
    ("ML", "Mali"),
    ("MT", "Malta"),
    ("MH", "Marshall Islands"),
    ("MQ", "Martinique"),
    ("MR", "Mauritania"),
    ("MU", "Mauritius"),
    ("YT", "Mayotte"),
    ("MX", "Mexico"),
    ("FM", "Micronesia"),
    ("MD", "Moldova"),
    ("MC", "Monaco"),
    ("MN", "Mongolia"),
    ("ME", "Montenegro"),
    ("MS", "Montserrat"),
    ("MA", "Morocco"),
    ("MZ", "Mozambique"),
    ("MM", "Myanmar"),
    ("NA", "Namibia"),
    ("NR", "Nauru"),
    ("NP", "Nepal"),
    ("NL", "Netherlands"),
    ("NC", "New Caledonia"),
    ("NZ", "New Zealand"),
    ("NI", "Nicaragua"),
    ("NE", "Niger"),
    ("NG", "Nigeria"),
    ("NU", "Niue"),
    ("NF", "Norfolk Island"),
    ("MK", "North Macedonia"),
    ("MP", "Northern Mariana Islands"),
    ("NO", "Norway"),
    ("OM", "Oman"),
    ("PK", "Pakistan"),
    ("PW", "Palau"),
    ("PS", "Palestine"),
    ("PA", "Panama"),
    ("PG", "Papua New Guinea"),
    ("PY", "Paraguay"),
    ("PE", "Peru"),
    ("PH", "Philippines"),
    ("PN", "Pitcairn"),
    ("PL", "Poland"),
    ("PT", "Portugal"),
    ("PR", "Puerto Rico"),
    ("QA", "Qatar"),
    ("RE", "Réunion"),
    ("RO", "Romania"),
    ("RU", "Russia"),
    ("RW", "Rwanda"),
    ("BL", "Saint Barthélemy"),
    ("SH", "Saint Helena, Ascension and Tristan da Cunha"),
    ("KN", "Saint Kitts and Nevis"),
    ("LC", "Saint Lucia"),
    ("MF", "Saint Martin (French part)"),
    ("PM", "Saint Pierre and Miquelon"),
    ("VC", "Saint Vincent and the Grenadines"),
    ("WS", "Samoa"),
    ("SM", "San Marino"),
    ("ST", "Sao Tome and Principe"),
    ("SA", "Saudi Arabia"),
    ("SN", "Senegal"),
    ("RS", "Serbia"),
    ("SC", "Seychelles"),
    ("SL", "Sierra Leone"),
    ("SG", "Singapore"),
    ("SX", "Sint Maarten (Dutch part)"),
    ("SK", "Slovakia"),
    ("SI", "Slovenia"),
    ("SB", "Solomon Islands"),
    ("SO", "Somalia"),
    ("ZA", "South Africa"),
    ("GS", "South Georgia and the South Sandwich Islands"),
    ("SS", "South Sudan"),
    ("ES", "Spain"),
    ("LK", "Sri Lanka"),
    ("SD", "Sudan"),
    ("SR", "Suriname"),
    ("SJ", "Svalbard and Jan Mayen"),
    ("SE", "Sweden"),
    ("CH", "Switzerland"),
    ("SY", "Syria"),
    ("TW", "Taiwan"),
    ("TJ", "Tajikistan"),
    ("TZ", "Tanzania"),
    ("TH", "Thailand"),
    ("TL", "Timor-Leste"),
    ("TG", "Togo"),
    ("TK", "Tokelau"),
    ("TO", "Tonga"),
    ("TT", "Trinidad and Tobago"),
    ("TN", "Tunisia"),
    ("TM", "Turkmenistan"),
    ("TC", "Turks and Caicos Islands"),
    ("TV", "Tuvalu"),
    ("UG", "Uganda"),
    ("UA", "Ukraine"),
    ("AE", "United Arab Emirates"),
    ("GB", "United Kingdom"),
    ("US", "United States"),
    ("UM", "United States Minor Outlying Islands"),
    ("UY", "Uruguay"),
    ("UZ", "Uzbekistan"),
    ("VU", "Vanuatu"),
    ("VE", "Venezuela"),
    ("VN", "Vietnam"),
    ("VG", "Virgin Islands (British)"),
    ("VI", "Virgin Islands (U.S.)"),
    ("WF", "Wallis and Futuna"),
    ("EH", "Western Sahara"),
    ("YE", "Yemen"),
    ("ZM", "Zambia"),
    ("ZW", "Zimbabwe"),
];

/// All 81 Turkish provinces (`CountryCityService.TurkeyFallback`).
pub const TURKEY_CITIES: &[&str] = &[
    "Adana",
    "Adıyaman",
    "Afyonkarahisar",
    "Ağrı",
    "Amasya",
    "Ankara",
    "Antalya",
    "Ardahan",
    "Artvin",
    "Aydın",
    "Balıkesir",
    "Bartın",
    "Batman",
    "Bayburt",
    "Bilecik",
    "Bingöl",
    "Bitlis",
    "Bolu",
    "Burdur",
    "Bursa",
    "Çanakkale",
    "Çankırı",
    "Çorum",
    "Denizli",
    "Diyarbakır",
    "Düzce",
    "Edirne",
    "Elazığ",
    "Erzincan",
    "Erzurum",
    "Eskişehir",
    "Gaziantep",
    "Giresun",
    "Gümüşhane",
    "Hakkâri",
    "Hatay",
    "Iğdır",
    "Isparta",
    "İstanbul",
    "İzmir",
    "Kars",
    "Kastamonu",
    "Kayseri",
    "Kırklareli",
    "Kırıkkale",
    "Kırşehir",
    "Kilis",
    "Kocaeli",
    "Konya",
    "Kütahya",
    "Malatya",
    "Manisa",
    "Kahramanmaraş",
    "Mardin",
    "Mersin",
    "Muğla",
    "Muş",
    "Nevşehir",
    "Niğde",
    "Ordu",
    "Osmaniye",
    "Rize",
    "Sakarya",
    "Samsun",
    "Şanlıurfa",
    "Siirt",
    "Sinop",
    "Sivas",
    "Şırnak",
    "Tekirdağ",
    "Tokat",
    "Trabzon",
    "Tunceli",
    "Uşak",
    "Van",
    "Yalova",
    "Yozgat",
    "Zonguldak",
    "Aksaray",
    "Karaman",
    "Karabük",
];

/// Legacy placeholder values: strip these from old on-disk caches.
const LEGACY_CITY_PLACEHOLDERS: &[&str] = &[
    "Capital City",
    "North District",
    "South District",
    "East District",
    "West District",
    "Central",
    "Coastal",
    "Highland",
];

/// Major Vietnamese cities, so the picker works without the countriesnow.space cache.
const VIETNAM_CITIES: &[&str] = &[
    "Hanoi",
    "Ho Chi Minh City",
    "Da Nang",
    "Hai Phong",
    "Can Tho",
    "Hue",
    "Nha Trang",
    "Da Lat",
];

/// Major Thai cities, so the picker works without the countriesnow.space cache.
const THAILAND_CITIES: &[&str] = &[
    "Bangkok",
    "Chiang Mai",
    "Phuket",
    "Pattaya",
    "Khon Kaen",
    "Hat Yai",
    "Udon Thani",
    "Surat Thani",
];

static CACHE: LazyLock<Mutex<HashMap<String, Vec<String>>>> =
    LazyLock::new(|| Mutex::new(load_city_cache()));

/// ISO code → exact country name expected by the cities endpoint.
static API_NAMES: LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Full country list from countriesnow.space; loaded from the previous session's disk cache on
/// first access and replaced by `fetch_countries()` when the API answers.
static COUNTRY_CACHE: LazyLock<Mutex<Vec<(String, String)>>> =
    LazyLock::new(|| Mutex::new(load_countries_cache()));

fn cache_dir() -> PathBuf {
    opentaskbar_core::paths::shared_app_data_dir()
}

fn cache_file() -> PathBuf {
    cache_dir().join("country-city-cache.json")
}

fn countries_cache_file() -> PathBuf {
    cache_dir().join("countries-cache.json")
}

fn load_city_cache() -> HashMap<String, Vec<String>> {
    let Ok(raw) = std::fs::read_to_string(cache_file()) else {
        return HashMap::new();
    };
    let mut cache: HashMap<String, Vec<String>> = serde_json::from_str(&raw).unwrap_or_default();
    for cities in cache.values_mut() {
        cities.retain(|city| !LEGACY_CITY_PLACEHOLDERS.contains(&city.as_str()));
    }
    cache.retain(|_, cities| !cities.is_empty());
    cache
}

fn load_countries_cache() -> Vec<(String, String)> {
    let Ok(raw) = std::fs::read_to_string(countries_cache_file()) else {
        return Vec::new();
    };
    parse_countries_payload(&raw)
}

/// Countries for the picker: the API-backed list when available, otherwise the complete
/// offline ISO 3166-1 catalogue.
pub fn countries() -> Vec<(String, String)> {
    if let Ok(list) = COUNTRY_CACHE.lock()
        && !list.is_empty()
    {
        return list.clone();
    }
    COUNTRIES
        .iter()
        .map(|(c, n)| ((*c).to_owned(), (*n).to_owned()))
        .collect()
}

fn is_turkey(country: &str) -> bool {
    let c = country.trim().to_ascii_lowercase();
    matches!(c.as_str(), "tr" | "tur" | "turkey" | "türkiye" | "turkiye")
}

/// Resolves a country name or ISO code (including API spellings) to its two-letter ISO code.
pub fn country_code_for(country: &str) -> Option<String> {
    let needle = country.trim().to_lowercase();
    let matches = |code: &str, name: &str| {
        code.eq_ignore_ascii_case(&needle)
            || name.to_lowercase() == needle
            || (is_turkey(name) && is_turkey(country))
    };
    if let Ok(list) = COUNTRY_CACHE.lock()
        && let Some((code, _)) = list.iter().find(|(code, name)| matches(code, name))
    {
        return Some(code.clone());
    }
    COUNTRIES
        .iter()
        .find(|(code, name)| matches(code, name))
        .map(|(code, _)| (*code).to_owned())
}

fn code_for(country: &str) -> Option<String> {
    country_code_for(country)
}

/// Cities for a country. Turkey always returns all 81 provinces; other countries use the
/// countriesnow.space cache (when populated) and a small deterministic fallback.
pub fn cities(country: &str) -> Vec<String> {
    let code = code_for(country).unwrap_or_else(|| country.trim().to_owned());
    if is_turkey(country) || code.eq_ignore_ascii_case("TR") {
        return TURKEY_CITIES.iter().map(|s| (*s).to_owned()).collect();
    }
    if let Ok(map) = CACHE.lock()
        && let Some(list) = map.get(&code.to_ascii_uppercase())
    {
        return list.clone();
    }
    match code.to_ascii_uppercase().as_str() {
        "VN" => return VIETNAM_CITIES.iter().map(|s| (*s).to_owned()).collect(),
        "TH" => return THAILAND_CITIES.iter().map(|s| (*s).to_owned()).collect(),
        _ => {}
    }
    Vec::new()
}

/// Returns `true` when `country` already has a complete city list locally (all
/// 81 Turkish provinces offline, or an API-populated cache entry) rather than an
/// empty list or the small 8-city static fallback (`VN` / `TH`).
pub fn has_full_city_list(country: &str) -> bool {
    let trimmed = country.trim();
    if trimmed.is_empty() {
        return false;
    }
    let code = code_for(trimmed).unwrap_or_else(|| trimmed.to_owned());
    if is_turkey(trimmed) || code.eq_ignore_ascii_case("TR") {
        return true;
    }
    CACHE.lock().is_ok_and(|map| {
        map.get(&code.to_ascii_uppercase())
            .is_some_and(|list| !list.is_empty())
    })
}

/// Reverse lookup used by the settings city picker (`FindCachedCountryForCity`).
pub fn find_cached_country_for_city(city: &str) -> Option<&'static str> {
    let needle = city.trim().to_ascii_lowercase();
    if canonical_turkish_city(city.trim()).is_some() {
        return Some("TR");
    }
    if VIETNAM_CITIES
        .iter()
        .any(|c| c.to_ascii_lowercase() == needle)
    {
        return Some("VN");
    }
    if THAILAND_CITIES
        .iter()
        .any(|c| c.to_ascii_lowercase() == needle)
    {
        return Some("TH");
    }
    if let Ok(map) = CACHE.lock() {
        for (code, list) in map.iter() {
            if list.iter().any(|c| c.to_ascii_lowercase() == needle) {
                return COUNTRIES.iter().find(|(c, _)| *c == code).map(|(c, _)| *c);
            }
        }
    }
    None
}

/// Pure parser for countriesnow.space `/countries/cities` payloads.
pub fn parse_cities_payload(json: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let value = v
        .get("data")
        .and_then(|d| d.as_array())
        .or_else(|| v.as_array());
    let Some(items) = value else {
        return Vec::new();
    };
    let mut out: Vec<String> = items
        .iter()
        .filter_map(|x| {
            let s = x.as_str()?;
            let s = s.trim();
            (!s.is_empty()).then(|| s.to_owned())
        })
        .collect();
    out.sort_by_key(|s| s.to_ascii_lowercase());
    out.dedup_by_key(|s| s.to_ascii_lowercase());
    out
}

/// Pure parser for countriesnow.space `/countries/iso` payloads. Known ISO codes keep the offline
/// catalogue's display names so flags and persisted `"City, Country"` labels stay stable.
pub fn parse_countries_payload(json: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let items = v
        .get("data")
        .and_then(|d| d.as_array())
        .or_else(|| v.as_array());
    let Some(items) = items else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out: Vec<(String, String)> = items
        .iter()
        .filter_map(|item| {
            let code = item
                .get("Iso2")
                .or_else(|| item.get("iso2"))
                .or_else(|| item.get("isoCode"))
                .or_else(|| item.get("code"))
                .and_then(|c| c.as_str())
                .unwrap_or_default()
                .trim()
                .to_ascii_uppercase();
            if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
                return None;
            }
            let name = item
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or_default()
                .trim();
            if name.is_empty() || !seen.insert(code.clone()) {
                return None;
            }
            let display = COUNTRIES
                .iter()
                .find(|(c, _)| *c == code)
                .map(|(_, n)| (*n).to_owned())
                .unwrap_or_else(|| name.to_owned());
            Some((code, display))
        })
        .collect();
    out.sort_by_key(|a| a.1.to_lowercase());
    out
}

fn winhttp_request(host: &str, path: &str, method: &str, body: &[u8]) -> Option<String> {
    let mut cfg = crate::http::HttpCfg::new("OpenTaskbar/1.0");
    cfg.timeouts = [2_000, 2_000, 3_000, 4_000];
    cfg.max_response_bytes = Some(256 * 1024);
    if !body.is_empty() {
        cfg.headers
            .push(("Content-Type".to_owned(), "application/json".to_owned()));
        cfg.body = body.to_vec();
    }
    let mut bytes = Vec::new();
    let status = crate::http::request(&cfg, host, path, method, |chunk| {
        bytes.extend_from_slice(chunk)
    })?;
    // The API answers errors with a JSON body; never feed those to the parsers.
    if !(200..300).contains(&status) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn winhttp_get(host: &str, path: &str) -> Option<String> {
    winhttp_request(host, path, "GET", &[])
}

/// Live countriesnow.space lookup for the full country list. Memory/disk cached; a partial or
/// malformed response is ignored so it cannot replace the complete offline catalogue.
pub fn fetch_countries() -> Vec<(String, String)> {
    let fetched = winhttp_get("countriesnow.space", "/api/v0.1/countries/iso").and_then(|body| {
        // Keep the API's own spellings for city lookups (`Czechia` → `Czech Republic`).
        let api_names: HashMap<String, String> = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v.get("data").and_then(|d| d.as_array()).cloned())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let code = item.get("Iso2")?.as_str()?.trim().to_ascii_uppercase();
                        let name = item.get("name")?.as_str()?.trim().to_owned();
                        (!name.is_empty()).then_some((code, name))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let list = parse_countries_payload(&body);
        (list.len() >= COUNTRIES.len() / 2).then_some((list, api_names))
    });
    if let Some((api, api_names)) = fetched {
        if let Ok(mut names) = API_NAMES.lock() {
            *names = api_names;
        }
        // Merge instead of replacing: the offline catalogue has more entries than the API,
        // and unknown API codes are still offered in the picker.
        let mut merged: HashMap<String, String> = COUNTRIES
            .iter()
            .map(|(code, name)| ((*code).to_owned(), (*name).to_owned()))
            .collect();
        for (code, name) in api {
            merged.entry(code).or_insert(name);
        }
        let mut list: Vec<(String, String)> = merged.into_iter().collect();
        list.sort_by_key(|a| a.1.to_lowercase());
        if let Ok(mut cache) = COUNTRY_CACHE.lock() {
            *cache = list.clone();
        }
        let path = countries_cache_file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let entries: Vec<serde_json::Value> = list
            .iter()
            .map(|(code, name)| serde_json::json!({ "Iso2": code, "name": name }))
            .collect();
        let _ = std::fs::write(&path, serde_json::to_string(&entries).unwrap_or_default());
    }
    countries()
}

/// The API transliterates Turkish names (`Istanbul`, `Diyarbakir`); restore the canonical
/// province spelling when the folded names match so saved locations stay readable.
fn canonical_turkish_city(name: &str) -> Option<&'static str> {
    fn fold(value: &str) -> String {
        value
            .replace('İ', "I")
            .to_lowercase()
            .replace('ı', "i")
            .replace('ş', "s")
            .replace('ğ', "g")
            .replace('ü', "u")
            .replace('ö', "o")
            .replace('ç', "c")
            .replace('â', "a")
            .replace('î', "i")
            .replace('û', "u")
    }
    let needle = fold(name);
    TURKEY_CITIES
        .iter()
        .copied()
        .find(|province| fold(province) == needle)
}

/// Live countriesnow.space lookup, cached in memory and on disk.
pub fn fetch_cities(country: &str) -> Vec<String> {
    let code = code_for(country).unwrap_or_else(|| country.trim().to_owned());
    let key = code.to_ascii_uppercase();
    if let Ok(map) = CACHE.lock()
        && let Some(list) = map.get(&key)
    {
        return list.clone();
    }
    // The canonical endpoint is POST /countries/cities with a JSON body; the GET `?q=` form
    // answers 404 (and `winhttp_request` rejects non-2xx bodies).
    let api_name = API_NAMES
        .lock()
        .ok()
        .and_then(|names| names.get(&key).cloned())
        .unwrap_or_else(|| country.to_owned());
    let body =
        serde_json::to_string(&serde_json::json!({ "country": api_name })).unwrap_or_default();
    let list = winhttp_request(
        "countriesnow.space",
        "/api/v0.1/countries/cities",
        "POST",
        body.as_bytes(),
    )
    .map(|response| parse_cities_payload(&response))
    .map(|cities| {
        if key == "TR" {
            cities
                .into_iter()
                .map(|city| {
                    canonical_turkish_city(&city)
                        .map(str::to_owned)
                        .unwrap_or(city)
                })
                .collect()
        } else {
            cities
        }
    })
    .filter(|v| !v.is_empty())
    .unwrap_or_else(|| cities(country));
    // Failed requests must not persist an empty result or block a later retry.
    if list.is_empty() {
        return list;
    }
    if let Ok(mut map) = CACHE.lock() {
        map.insert(key.clone(), list.clone());
    }
    let path = cache_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let mut merged: serde_json::Value =
            serde_json::from_str(&existing).unwrap_or_else(|_| serde_json::json!({}));
        if let Some(obj) = merged.as_object_mut() {
            obj.insert(key, serde_json::to_value(&list).unwrap_or_default());
        }
        let _ = std::fs::write(&path, serde_json::to_string(&merged).unwrap_or_default());
    } else {
        let mut root = serde_json::Map::new();
        root.insert(key, serde_json::to_value(&list).unwrap_or_default());
        let _ = std::fs::write(&path, serde_json::to_string(&root).unwrap_or_default());
    }
    list
}

/// Outcome of the Windows location-capability check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocationAccess {
    Granted,
    Denied,
    Unavailable,
}

/// A single raw geolocation fix emitted by the WinRT probe (status + optional address/coordinates).
#[derive(Clone, Debug, PartialEq)]
pub struct GeolocationSample {
    /// Raw `GeolocationAccessStatus` value (1 = Allowed, 2/3/4 = denied/disabled).
    pub access: i32,
    pub city: String,
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
}

impl GeolocationSample {
    pub fn has_coordinates(&self) -> bool {
        self.latitude.is_finite()
            && self.longitude.is_finite()
            && self.latitude.abs() <= 90.0
            && self.longitude.abs() <= 180.0
            && (self.latitude != 0.0 || self.longitude != 0.0)
    }
}

/// Maps `Windows.Devices.Geolocation.GeolocationAccessStatus` to the decision-table enum.
pub fn location_access_from_status(status: i32) -> LocationAccess {
    match status {
        1 => LocationAccess::Granted,
        2..=4 => LocationAccess::Denied,
        _ => LocationAccess::Unavailable,
    }
}

/// Pure auto-fill decision: only an empty saved city with granted access may be overwritten.
pub fn should_auto_geolocate(saved_city: &str, access: LocationAccess) -> bool {
    saved_city.trim().is_empty() && access == LocationAccess::Granted
}

/// Parses the `status|city|country|lat|lon` line printed by the PowerShell probe.
pub fn parse_geolocation_response(raw: &str) -> Option<GeolocationSample> {
    let line = raw.lines().find(|line| !line.trim().is_empty())?.trim();
    let mut fields = line.split('|');
    let access = fields.next()?.trim().parse::<i32>().ok()?;
    let city = fields.next().unwrap_or_default().trim().to_owned();
    let country = fields.next().unwrap_or_default().trim().to_owned();
    let latitude = fields
        .next()
        .unwrap_or_default()
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0);
    let longitude = fields
        .next()
        .unwrap_or_default()
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0);
    Some(GeolocationSample {
        access,
        city,
        country,
        latitude,
        longitude,
    })
}

/// Converts a country hint (ISO code, English or Turkish name) to the catalogue display name.
/// Unknown or empty hints fall back to the offline catalogue's first country.
pub fn country_display_name(hint: &str) -> String {
    let hint = hint.trim();
    if hint.is_empty() {
        return COUNTRIES[0].1.to_owned();
    }
    if let Some((_, name)) = COUNTRIES.iter().find(|(code, name)| {
        code.eq_ignore_ascii_case(hint)
            || name.eq_ignore_ascii_case(hint)
            || (is_turkey(name) && is_turkey(hint))
    }) {
        return (*name).to_owned();
    }
    hint.to_owned()
}

/// Resolves a city/country hint pair through the offline catalogue. A missing country hint is
/// inferred from the cached city list before falling back to the catalogue default.
pub fn resolve_location(country_hint: &str, city_hint: &str) -> Option<(String, String)> {
    let city = city_hint.trim();
    if city.is_empty() {
        return None;
    }
    let country = if country_hint.trim().is_empty() {
        find_cached_country_for_city(city)
            .map(country_display_name)
            .unwrap_or_else(|| country_display_name(""))
    } else {
        country_display_name(country_hint)
    };
    Some((country, city.to_owned()))
}

/// Reads the per-user Windows "Let apps access your location" consent store. `None` means the
/// registry is inconclusive, in which case `RequestAccessAsync` remains authoritative.
fn registry_location_permission() -> Option<bool> {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_READ, REG_SZ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    let path: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\location\0"
        .encode_utf16()
        .collect();
    let value: Vec<u16> = "Value\0".encode_utf16().collect();
    unsafe {
        let mut key: *mut std::ffi::c_void = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut kind = 0u32;
        let mut data = [0u16; 32];
        let mut len = (data.len() * 2) as u32;
        let ok = RegQueryValueExW(
            key,
            value.as_ptr(),
            std::ptr::null(),
            &mut kind,
            data.as_mut_ptr().cast(),
            &mut len,
        ) == 0;
        RegCloseKey(key);
        if !ok || kind != REG_SZ {
            return None;
        }
        let count = (len as usize / 2).min(data.len());
        let consent = String::from_utf16_lossy(&data[..count])
            .trim()
            .to_ascii_lowercase();
        match consent.as_str() {
            "allow" => Some(true),
            "deny" => Some(false),
            _ => None,
        }
    }
}

fn geolocation_sample() -> Option<GeolocationSample> {
    let ps = r#"
$ErrorActionPreference = 'Stop'
try {
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  $t = [Windows.Devices.Geolocation.Geolocator, Windows.Devices.Geolocation, ContentType = WindowsRuntime]
  $status = [int]($t::RequestAccessAsync().AsTask().GetAwaiter().GetResult())
  if ($status -ne 1) { "$status|||0|0"; exit }
  $g = New-Object $t
  $g.DesiredAccuracy = 100
  $p = $g.GetGeopositionAsync().AsTask().GetAwaiter().GetResult()
  $city = $p.CivicAddress.City
  $country = $p.CivicAddress.Country
  $lat = $p.Coordinate.Point.Position.Latitude
  $lon = $p.Coordinate.Point.Position.Longitude
  "{0}|{1}|{2}|{3}|{4}" -f $status, $city, $country, $lat, $lon
} catch {
  "-1|||0|0"
}
"#;
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    parse_geolocation_response(&String::from_utf8_lossy(&out.stdout))
}

/// Best-effort Windows geolocation: checks the capability consent store, asks WinRT for
/// permission, then resolves a `(country, city)` pair from the civic address, `reverse_geocode`
/// of the coordinate fix, or the offline catalogue. `None` means denied/unavailable — callers
/// silently keep their saved location.
pub fn geolocate_with<F>(reverse_geocode: F) -> Option<(String, String)>
where
    F: FnOnce(f64, f64, &str) -> Option<(String, String)>,
{
    if registry_location_permission() == Some(false) {
        return None;
    }
    let sample = geolocation_sample()?;
    if location_access_from_status(sample.access) != LocationAccess::Granted {
        return None;
    }
    if let Some(pair) = resolve_location(&sample.country, &sample.city) {
        return Some(pair);
    }
    if sample.has_coordinates()
        && let Some((country, city)) = reverse_geocode(sample.latitude, sample.longitude, "en")
    {
        return resolve_location(&country, &city);
    }
    None
}

/// Normalises the UI language to an Open-Meteo `language` query value.
pub fn weather_language(lang: &str) -> &'static str {
    let l = lang.trim().to_ascii_lowercase();
    if l.starts_with("tr") {
        "tr"
    } else if l.starts_with("de") {
        "de"
    } else if l.starts_with("fr") {
        "fr"
    } else if l.starts_with("es") {
        "es"
    } else if l.starts_with("it") {
        "it"
    } else if l.starts_with("ja") {
        "ja"
    } else if l.starts_with("ko") {
        "ko"
    } else if l.starts_with("ru") {
        "ru"
    } else if l.starts_with("pl") {
        "pl"
    } else if l.starts_with("nl") {
        "nl"
    } else if l.starts_with("zh") {
        "zh"
    } else if l.starts_with("uk") {
        "uk"
    } else if l.starts_with("pt") {
        "pt"
    } else {
        "en"
    }
}

/// `WeatherService` protects `dayCount` by clamping to 1..=7.
pub fn clamp_day_count(n: i32) -> u8 {
    n.clamp(1, 7) as u8
}

/// `Describe()` icon key for a WMO weather code (used by the forecast icon glyph switch).
pub fn weather_icon_key(code: i64) -> &'static str {
    match code {
        0 => "Clear",
        1 | 2 => "PartlyCloudy",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "SnowShowers",
        95..=99 => "Thunderstorm",
        _ => "Cloudy",
    }
}

/// Builds the Open-Meteo forecast path with a language and sanitised day count.
pub fn forecast_path(lat: f64, lon: f64, language: &str, day_count: i32) -> String {
    format!(
        "/v1/forecast?latitude={lat:.3}&longitude={lon:.3}&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days={}&timezone=auto&language={}",
        clamp_day_count(day_count),
        weather_language(language)
    )
}

#[cfg(test)]
#[path = "../tests/unit/country_city_tests.rs"]
mod tests;
