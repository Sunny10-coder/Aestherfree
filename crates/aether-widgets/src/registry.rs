//! The 72-widget registry.
//!
//! Every widget declares the capabilities it needs. If the platform reports a
//! capability unavailable, the widget renders its unavailable state and the
//! scheduler stops polling it — no fabricated numbers, no wasted timer wakeups.

use aether_sysinfo::Capability;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Category {
    System,
    Storage,
    Productivity,
    Media,
    Files,
    Lifestyle,
    Developer,
    Automation,
}

impl Category {
    pub const ALL: [Category; 8] = [
        Category::System,
        Category::Storage,
        Category::Productivity,
        Category::Media,
        Category::Files,
        Category::Lifestyle,
        Category::Developer,
        Category::Automation,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Category::System => "System monitoring",
            Category::Storage => "Storage & networking",
            Category::Productivity => "Productivity",
            Category::Media => "Media & hardware",
            Category::Files => "Files & applications",
            Category::Lifestyle => "Lifestyle & information",
            Category::Developer => "Developer & AI",
            Category::Automation => "Automation & desktop",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Desktop,
    Dock,
    Notch,
    ControlCenter,
}

#[derive(Clone, Debug)]
pub struct WidgetDef {
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    /// Capabilities that must be available for real data.
    pub requires: &'static [Capability],
    /// Baseline refresh interval; the scheduler never polls faster than its floor.
    pub poll_ms: u64,
    pub min_size: (f32, f32),
    pub default_size: (f32, f32),
    pub surfaces: &'static [Surface],
}

macro_rules! w {
    ($id:expr, $name:expr, $cat:ident, [$($cap:ident),*], $poll:expr, $min:expr, $def:expr, [$($sur:ident),*]) => {
        WidgetDef {
            id: $id,
            name: $name,
            category: Category::$cat,
            requires: &[$(Capability::$cap),*],
            poll_ms: $poll,
            min_size: $min,
            default_size: $def,
            surfaces: &[$(Surface::$sur),*],
        }
    };
}

/// All 72 widgets, in the order they appear in Settings.
pub const WIDGETS: &[WidgetDef] = &[
    // --- System monitoring (9) ---
    w!(
        "cpu-utilization",
        "CPU utilization",
        System,
        [CpuUtilization],
        1000,
        (120.0, 60.0),
        (240.0, 140.0),
        [Desktop, Dock, Notch, ControlCenter]
    ),
    w!(
        "cpu-temperature",
        "CPU temperature",
        System,
        [CpuTemperature],
        2000,
        (120.0, 60.0),
        (200.0, 120.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "gpu-utilization",
        "GPU utilization",
        System,
        [GpuUtilization],
        1000,
        (120.0, 60.0),
        (240.0, 140.0),
        [Desktop, Dock, ControlCenter]
    ),
    w!(
        "gpu-temperature",
        "GPU temperature",
        System,
        [GpuTemperature],
        2000,
        (120.0, 60.0),
        (200.0, 120.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "gpu-vram",
        "GPU VRAM",
        System,
        [GpuMemory],
        1000,
        (160.0, 60.0),
        (240.0, 100.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "ram-usage",
        "RAM usage",
        System,
        [Memory],
        1000,
        (120.0, 60.0),
        (240.0, 140.0),
        [Desktop, Dock, Notch, ControlCenter]
    ),
    w!(
        "uptime",
        "System uptime",
        System,
        [],
        60_000,
        (140.0, 40.0),
        (220.0, 70.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "fan-speed",
        "Fan speed",
        System,
        [FanSpeed],
        2000,
        (120.0, 60.0),
        (200.0, 110.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "battery-health",
        "Battery health",
        System,
        [BatteryHealth],
        60_000,
        (160.0, 60.0),
        (240.0, 130.0),
        [Desktop, Notch, ControlCenter]
    ),
    // --- Storage & networking (9) ---
    w!(
        "disk-usage",
        "Disk usage",
        Storage,
        [DiskActivity],
        5000,
        (160.0, 60.0),
        (260.0, 160.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "disk-activity",
        "Disk activity",
        Storage,
        [DiskActivity],
        1000,
        (160.0, 60.0),
        (260.0, 140.0),
        [Desktop, Dock, ControlCenter]
    ),
    w!(
        "drive-health",
        "Drive health",
        Storage,
        [DiskHealth],
        300_000,
        (160.0, 60.0),
        (280.0, 140.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "upload-speed",
        "Upload speed",
        Storage,
        [NetworkThroughput],
        1000,
        (100.0, 40.0),
        (180.0, 100.0),
        [Desktop, Dock, Notch, ControlCenter]
    ),
    w!(
        "download-speed",
        "Download speed",
        Storage,
        [NetworkThroughput],
        1000,
        (100.0, 40.0),
        (180.0, 100.0),
        [Desktop, Dock, Notch, ControlCenter]
    ),
    w!(
        "network-latency",
        "Network latency",
        Storage,
        [NetworkLatency],
        5000,
        (120.0, 40.0),
        (200.0, 110.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "wifi-signal",
        "Wi-Fi signal",
        Storage,
        [WifiSignal],
        5000,
        (100.0, 40.0),
        (180.0, 100.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "local-ip",
        "Local IP address",
        Storage,
        [NetworkThroughput],
        60_000,
        (180.0, 40.0),
        (260.0, 80.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "network-history",
        "Network usage history",
        Storage,
        [NetworkThroughput],
        2000,
        (240.0, 80.0),
        (360.0, 160.0),
        [Desktop, ControlCenter]
    ),
    // --- Productivity (9) ---
    w!(
        "clock",
        "Clock",
        Productivity,
        [],
        1000,
        (120.0, 40.0),
        (220.0, 90.0),
        [Desktop, Dock, Notch, ControlCenter]
    ),
    w!(
        "world-clock",
        "World clock",
        Productivity,
        [],
        1000,
        (160.0, 60.0),
        (240.0, 160.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "calendar",
        "Calendar",
        Productivity,
        [],
        60_000,
        (200.0, 160.0),
        (320.0, 280.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "appointments",
        "Upcoming appointments",
        Productivity,
        [],
        60_000,
        (220.0, 120.0),
        (340.0, 220.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "todo",
        "To-do list",
        Productivity,
        [],
        5000,
        (200.0, 120.0),
        (300.0, 260.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "notes",
        "Notes",
        Productivity,
        [],
        5000,
        (200.0, 120.0),
        (300.0, 260.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "pomodoro",
        "Pomodoro timer",
        Productivity,
        [],
        1000,
        (140.0, 80.0),
        (200.0, 140.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "stopwatch",
        "Stopwatch",
        Productivity,
        [],
        100,
        (140.0, 80.0),
        (200.0, 140.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "countdown",
        "Countdown",
        Productivity,
        [],
        1000,
        (140.0, 80.0),
        (200.0, 140.0),
        [Desktop, Notch, ControlCenter]
    ),
    // --- Media & hardware (9) ---
    w!(
        "now-playing",
        "Now playing",
        Media,
        [],
        1000,
        (200.0, 60.0),
        (320.0, 160.0),
        [Desktop, Dock, Notch, ControlCenter]
    ),
    w!(
        "album-art",
        "Album artwork",
        Media,
        [],
        1000,
        (120.0, 120.0),
        (200.0, 200.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "audio-visualizer",
        "Audio visualizer",
        Media,
        [VolumeControl],
        33,
        (200.0, 80.0),
        (320.0, 140.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "lyrics",
        "Lyrics",
        Media,
        [],
        2000,
        (220.0, 100.0),
        (340.0, 200.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "volume-mixer",
        "Volume mixer",
        Media,
        [VolumeControl],
        1000,
        (220.0, 140.0),
        (320.0, 240.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "brightness",
        "Display brightness",
        Media,
        [BrightnessControl],
        2000,
        (160.0, 60.0),
        (240.0, 120.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "bluetooth-battery",
        "Bluetooth battery",
        Media,
        [BluetoothBattery],
        60_000,
        (180.0, 60.0),
        (260.0, 140.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "connected-devices",
        "Connected devices",
        Media,
        [BluetoothBattery],
        30_000,
        (200.0, 100.0),
        (300.0, 200.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "power-mode",
        "Power mode",
        Media,
        [],
        10_000,
        (160.0, 50.0),
        (240.0, 100.0),
        [Desktop, Notch, ControlCenter]
    ),
    // --- Files & applications (9) ---
    w!(
        "recent-files",
        "Recent files",
        Files,
        [],
        10_000,
        (220.0, 120.0),
        (320.0, 240.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "recent-apps",
        "Recent applications",
        Files,
        [],
        10_000,
        (200.0, 100.0),
        (300.0, 200.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "favorite-apps",
        "Favorite applications",
        Files,
        [],
        30_000,
        (200.0, 80.0),
        (300.0, 140.0),
        [Desktop, Dock, ControlCenter]
    ),
    w!(
        "favorite-folders",
        "Favorite folders",
        Files,
        [],
        30_000,
        (200.0, 100.0),
        (300.0, 200.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "clipboard-history",
        "Clipboard history",
        Files,
        [],
        1000,
        (220.0, 120.0),
        (320.0, 240.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "download-monitor",
        "Download monitor",
        Files,
        [],
        1000,
        (220.0, 80.0),
        (320.0, 160.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "transfer-monitor",
        "File transfer monitor",
        Files,
        [],
        500,
        (240.0, 80.0),
        (340.0, 170.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "drop-zone",
        "File drop zone",
        Files,
        [],
        1000,
        (160.0, 100.0),
        (260.0, 180.0),
        [Desktop, Dock, ControlCenter]
    ),
    w!(
        "recycle-bin",
        "Recycle Bin",
        Files,
        [DiskActivity],
        10_000,
        (120.0, 60.0),
        (200.0, 120.0),
        [Desktop, Dock, ControlCenter]
    ),
    // --- Lifestyle & information (9) ---
    w!(
        "weather-current",
        "Current weather",
        Lifestyle,
        [NetworkThroughput],
        600_000,
        (180.0, 100.0),
        (280.0, 180.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "weather-hourly",
        "Hourly forecast",
        Lifestyle,
        [NetworkThroughput],
        600_000,
        (240.0, 100.0),
        (340.0, 180.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "weather-weekly",
        "Weekly forecast",
        Lifestyle,
        [NetworkThroughput],
        900_000,
        (240.0, 100.0),
        (340.0, 180.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "air-quality",
        "Air quality",
        Lifestyle,
        [NetworkThroughput],
        900_000,
        (160.0, 80.0),
        (240.0, 140.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "sun-times",
        "Sunrise and sunset",
        Lifestyle,
        [],
        900_000,
        (180.0, 60.0),
        (260.0, 120.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "news",
        "News headlines",
        Lifestyle,
        [NetworkThroughput],
        900_000,
        (240.0, 100.0),
        (340.0, 220.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "currency",
        "Currency exchange",
        Lifestyle,
        [NetworkThroughput],
        900_000,
        (180.0, 60.0),
        (260.0, 130.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "stocks",
        "Stock watchlist",
        Lifestyle,
        [NetworkThroughput],
        60_000,
        (220.0, 100.0),
        (320.0, 220.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "photo-slideshow",
        "Photo slideshow",
        Lifestyle,
        [],
        10_000,
        (240.0, 140.0),
        (360.0, 240.0),
        [Desktop, ControlCenter]
    ),
    // --- Developer & AI (9) ---
    w!(
        "github-contributions",
        "GitHub contributions",
        Developer,
        [NetworkThroughput],
        3_600_000,
        (240.0, 80.0),
        (340.0, 140.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "repo-status",
        "Repository status",
        Developer,
        [],
        10_000,
        (220.0, 100.0),
        (320.0, 200.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "terminal",
        "Terminal",
        Developer,
        [],
        500,
        (280.0, 160.0),
        (420.0, 280.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "local-server",
        "Local server monitor",
        Developer,
        [NetworkLatency],
        5000,
        (220.0, 80.0),
        (320.0, 160.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "docker",
        "Docker status",
        Developer,
        [],
        10_000,
        (220.0, 100.0),
        (320.0, 200.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "ai-agent",
        "AI coding agent activity",
        Developer,
        [],
        2000,
        (240.0, 80.0),
        (340.0, 160.0),
        [Desktop, Dock, Notch, ControlCenter]
    ),
    w!(
        "ai-tokens",
        "AI token usage",
        Developer,
        [],
        30_000,
        (200.0, 60.0),
        (280.0, 130.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "local-model",
        "Local AI model status",
        Developer,
        [Memory],
        10_000,
        (220.0, 100.0),
        (320.0, 200.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "api-health",
        "API service health",
        Developer,
        [NetworkLatency],
        60_000,
        (220.0, 100.0),
        (320.0, 220.0),
        [Desktop, ControlCenter]
    ),
    // --- Automation & desktop (9) ---
    w!(
        "notification-center",
        "Notification center",
        Automation,
        [],
        1000,
        (220.0, 120.0),
        (320.0, 260.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "layout-switcher",
        "Window layout switcher",
        Automation,
        [],
        30_000,
        (200.0, 80.0),
        (300.0, 140.0),
        [Desktop, Dock, ControlCenter]
    ),
    w!(
        "workspace-selector",
        "Workspace selector",
        Automation,
        [],
        30_000,
        (160.0, 60.0),
        (240.0, 120.0),
        [Desktop, Dock, ControlCenter]
    ),
    w!(
        "quick-shortcuts",
        "Quick shortcuts",
        Automation,
        [],
        30_000,
        (200.0, 80.0),
        (300.0, 160.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "automation-runner",
        "Automation runner",
        Automation,
        [],
        5000,
        (220.0, 100.0),
        (320.0, 200.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "color-picker",
        "Color picker",
        Automation,
        [],
        100,
        (160.0, 100.0),
        (240.0, 200.0),
        [Desktop, Dock, ControlCenter]
    ),
    w!(
        "screenshot-tools",
        "Screenshot tools",
        Automation,
        [],
        30_000,
        (180.0, 60.0),
        (260.0, 120.0),
        [Desktop, ControlCenter]
    ),
    w!(
        "screen-recorder",
        "Screen recorder",
        Automation,
        [],
        1000,
        (180.0, 60.0),
        (260.0, 120.0),
        [Desktop, Notch, ControlCenter]
    ),
    w!(
        "system-alerts",
        "System alerts",
        Automation,
        [],
        5000,
        (220.0, 80.0),
        (320.0, 160.0),
        [Desktop, Notch, ControlCenter]
    ),
];

pub fn get(id: &str) -> Option<&'static WidgetDef> {
    WIDGETS.iter().find(|w| w.id == id)
}

pub fn by_category(cat: Category) -> Vec<&'static WidgetDef> {
    WIDGETS.iter().filter(|w| w.category == cat).collect()
}

pub fn for_surface(surface: Surface) -> Vec<&'static WidgetDef> {
    WIDGETS
        .iter()
        .filter(|w| w.surfaces.contains(&surface))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn exactly_seventy_two_widgets_with_unique_ids() {
        assert_eq!(WIDGETS.len(), 72);
        let ids: BTreeSet<_> = WIDGETS.iter().map(|w| w.id).collect();
        assert_eq!(ids.len(), 72, "widget ids must be unique");
        let names: BTreeSet<_> = WIDGETS.iter().map(|w| w.name).collect();
        assert_eq!(names.len(), 72, "widget names must be unique");
    }

    #[test]
    fn each_category_has_nine_widgets() {
        for cat in Category::ALL {
            let n = by_category(cat).len();
            assert_eq!(n, 9, "{:?} has {n} widgets", cat);
        }
        assert_eq!(Category::ALL.len() * 9, 72);
    }

    #[test]
    fn sizes_and_intervals_are_sane() {
        for w in WIDGETS {
            assert!(w.min_size.0 > 0.0 && w.min_size.1 > 0.0, "{}", w.id);
            assert!(
                w.default_size.0 >= w.min_size.0 && w.default_size.1 >= w.min_size.1,
                "{} default must be at least the minimum",
                w.id
            );
            assert!(w.poll_ms >= 33, "{} polls too fast", w.id);
            assert!(!w.surfaces.is_empty(), "{} has no surface", w.id);
        }
    }

    #[test]
    fn every_widget_is_reachable_by_id_and_surface() {
        for w in WIDGETS {
            assert_eq!(get(w.id).map(|d| d.id), Some(w.id));
            for s in w.surfaces {
                assert!(for_surface(*s).iter().any(|d| d.id == w.id));
            }
        }
        assert!(get("not-a-widget").is_none());
    }

    #[test]
    fn sensor_widgets_declare_their_capability() {
        // A temperature widget that does not declare the capability would happily
        // render a fabricated value, which is exactly what must not happen.
        assert_eq!(
            get("cpu-temperature").unwrap().requires,
            &[Capability::CpuTemperature]
        );
        assert_eq!(get("gpu-vram").unwrap().requires, &[Capability::GpuMemory]);
        assert!(get("clock").unwrap().requires.is_empty());
    }

    #[test]
    fn dock_surface_offers_a_compact_set() {
        let dock = for_surface(Surface::Dock);
        assert!(
            dock.len() >= 6 && dock.len() <= 15,
            "dock widgets: {}",
            dock.len()
        );
        assert!(dock.iter().any(|w| w.id == "now-playing"));
    }
}
