use crate::core::actions::collect_process_tree;
use crate::core::cpu_mem::compute_cpu_percent;
use crate::core::disk_net::{is_virtual_interface, parse_diskstats, parse_net_dev};
use crate::core::drm_fdinfo::parse_drm_fdinfo;
use crate::core::gpu::{
    parse_intel_gpu_top_json, parse_nvidia_pmon, parse_nvidia_smi, shorten_gpu_name,
};
use crate::core::net_per_proc::parse_nethogs_line;
use crate::format::{format_bytes, format_rate, format_uptime};

#[test]
fn test_formatters() {
    assert_eq!(format_bytes(0.0), "0 B");
    assert_eq!(format_bytes(2048.0), "2 KB");
    assert_eq!(format_bytes(5.0 * 1024.0 * 1024.0), "5.0 MB");
    assert_eq!(format_bytes(3.0 * 1024.0 * 1024.0 * 1024.0), "3.00 GB");
    assert_eq!(format_rate(None), "—");
    assert_eq!(format_rate(Some(512.0)), "512 B/s");
    assert_eq!(format_uptime(3661.0), "01:01:01");
    assert_eq!(format_uptime(90061.0), "1d 01:01:01");
}

#[test]
fn test_cpu_percent_delta() {
    let prev = [100, 0, 50, 800, 50, 0, 0, 0];
    let curr = [150, 0, 100, 1700, 50, 0, 0, 0];
    assert!((compute_cpu_percent(&prev, &curr) - 10.0).abs() < 0.01);
    assert_eq!(compute_cpu_percent(&prev, &prev), 0.0);
}

#[test]
fn test_diskstats_and_net_dev_filters() {
    let ds = "\
   7 0 loop0 10 0 20 0 0 0 0 0 0 0 0 0 0 0 0
 259 0 nvme0n1 100 5 2000 50 40 2 800 30 0 120 80 0 0 0 0
 259 1 nvme0n1p1 10 0 200 5 2 0 16 1 0 10 6 0 0 0 0
   8 0 sda 20 1 400 10 10 1 200 5 0 20 15 0 0 0 0
";
    let dmap = parse_diskstats(ds);
    assert_eq!(dmap.len(), 2);
    assert!(dmap.contains_key("nvme0n1"));
    assert!(dmap.contains_key("sda"));

    assert!(is_virtual_interface("docker0"));
    assert!(is_virtual_interface("br-abc123"));
    assert!(!is_virtual_interface("wlp9s0"));

    let nd = "\
Inter-|   Receive | Transmit
 face |bytes packets errs drop fifo frame compressed multicast|bytes packets errs drop fifo colls carrier compressed
    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0
docker0: 500 5 0 0 0 0 0 0 500 5 0 0 0 0 0 0
wlp9s0: 5000 10 0 0 0 0 0 0 2000 5 0 0 0 0 0 0
";
    let nmap = parse_net_dev(nd, false);
    assert_eq!(nmap.len(), 1);
    assert_eq!(nmap.get("wlp9s0"), Some(&(5000, 2000)));
}

#[test]
fn test_gpu_parsers_and_short_names() {
    assert_eq!(
        shorten_gpu_name("Intel Corporation TigerLake-H GT1 [UHD Graphics]", "intel"),
        "Intel UHD Graphics"
    );
    assert_eq!(
        shorten_gpu_name("NVIDIA RTX A2000 Laptop GPU", "nvidia"),
        "RTX A2000"
    );
    let smi = "0, NVIDIA RTX A2000 Laptop GPU, 15, 512, 4096, 56, 8.25, 420\n";
    let g = &parse_nvidia_smi(smi)[0];
    assert_eq!(g.utilization_percent, Some(15.0));
    assert_eq!(g.temperature_c, Some(56.0));
    assert_eq!(g.clock_mhz, Some(420));

    let pmon = "# gpu pid type sm mem enc dec jpg ofa fb ccpm command\n0 1234 G 18 5 0 2 0 0 256 - chrome\n";
    let pmap = parse_nvidia_pmon(pmon);
    assert_eq!(pmap.get(&1234), Some(&(18.0, Some(256 * 1024 * 1024))));

    let igt = r#"{
        "frequency": {"actual": 950.0},
        "power": {"GPU": 3.45},
        "engines": {"Render/3D/0": {"busy": 42.5}, "Video/0": {"busy": 15.0}}
    }"#;
    let parsed = parse_intel_gpu_top_json(igt).unwrap();
    assert_eq!(parsed.0, Some(42.5));
    assert_eq!(parsed.1, Some(950));
    assert_eq!(parsed.2, Some(3.45));
}

#[test]
fn test_nethogs_parser() {
    assert_eq!(
        parse_nethogs_line("/usr/bin/chrome/4321/1000\t10.5\t25.0\n"),
        Some((4321, 25.0 * 1024.0, 10.5 * 1024.0))
    );
    assert!(parse_nethogs_line("Refreshing:\n").is_none());
    assert!(parse_nethogs_line("garbage").is_none());
}

#[test]
fn test_drm_fdinfo_parser() {
    let raw = "\
pos:\t0
drm-driver:\ti915
drm-client-id:\t42
drm-engine-render:\t50000000 ns
drm-engine-video:\t10000000 ns
drm-resident-system0:\t2048 KiB
";
    let s = parse_drm_fdinfo(raw).unwrap();
    assert_eq!(s.driver, "i915");
    assert_eq!(s.client_id, "42");
    assert_eq!(s.engine_ns, 60_000_000);
    assert_eq!(s.mem_bytes, 2048 * 1024);
    assert!(parse_drm_fdinfo("pos: 0\nflags: 02100002\n").is_none());
}

#[test]
fn test_collect_process_tree() {
    let pairs = vec![(10, 1), (20, 10), (30, 10), (40, 20), (99, 1)];
    let tree = collect_process_tree(10, &pairs);
    // All descendants + root included, bottom-up so root 10 is last.
    assert_eq!(tree.len(), 4);
    assert_eq!(*tree.last().unwrap(), 10);
    assert!(tree.contains(&20));
    assert!(tree.contains(&30));
    assert!(tree.contains(&40));
    assert!(!tree.contains(&99));
}

#[test]
fn test_refuses_dangerous_pids() {
    use crate::core::actions::check_pid;
    // 0 and negatives address process groups / everything; 1 is init; our own PID is off limits.
    for bad in [i32::MIN, -1, 0, 1, std::process::id() as i32] {
        assert!(check_pid(bad).is_err(), "pid {bad} must be refused");
    }
    assert!(check_pid(4242).is_ok());
}

#[test]
fn test_start_time_parsing() {
    use crate::core::actions::{parse_start_time, proc_start_time};
    let stat = "123 (we ird) name) S 1 123 123 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 987654 1000 10 18446744073709551615";
    assert_eq!(parse_start_time(stat), Some(987654));
    assert_eq!(parse_start_time("garbage"), None);
    assert!(proc_start_time(std::process::id() as i32).is_some());
    assert!(proc_start_time(i32::MAX).is_none());
}

#[test]
fn test_config_roundtrip_and_validation() {
    use crate::config::{parse_sort, valid_sort, AppConfig};
    let mut c = AppConfig::default();
    c.window_width = 1300;
    c.refresh_ms = 2000;
    c.group_by_app = false;
    c.proc_sort = "7:desc".into();
    c.details_sort = "2:asc".into();
    let back = AppConfig::parse(&c.render());
    assert_eq!(back.window_width, 1300);
    assert_eq!(back.refresh_ms, 2000);
    assert!(!back.group_by_app);
    assert_eq!(back.proc_sort, "7:desc");
    assert_eq!(back.details_sort, "2:asc");
    // Garbage and out-of-range values fall back to the defaults.
    let bad = AppConfig::parse("refresh_ms=7\nproc_sort=99999:up\ndetails_sort=x\nwindow_width=10\n");
    assert_eq!(bad.refresh_ms, 1000);
    assert_eq!(bad.proc_sort, "5:desc");
    assert_eq!(bad.details_sort, "0:asc");
    assert_eq!(bad.window_width, 760);
    assert_eq!(parse_sort("5:desc"), Some((5, true)));
    assert_eq!(parse_sort("0:asc"), Some((0, false)));
    assert!(!valid_sort("5") && !valid_sort("5:") && !valid_sort("-1:asc") && !valid_sort("64:asc"));
}

#[test]
fn test_shortcut_list_editing() {
    use crate::shortcut::{format_list, parse_list, with_entry, without_entry};
    assert!(parse_list("@as []").is_empty());
    let l = parse_list("['custom0', 'custom1']");
    assert_eq!(l, vec!["custom0", "custom1"]);
    let added = with_entry(&l);
    assert_eq!(format_list(&added), "['custom0', 'custom1', 'syspulse']");
    assert_eq!(with_entry(&added), added, "adding twice changes nothing");
    assert_eq!(without_entry(&added), l);
    assert_eq!(format_list(&[]), "[]");
}

#[test]
fn test_theme_twins() {
    use crate::ui::theme::{variant_candidates, Mode};
    assert_eq!(variant_candidates("WhiteSur-Light-solid", true)[0], "WhiteSur-Dark-solid");
    assert!(variant_candidates("Mint-Y", true).contains(&"Mint-Y-Dark".to_string()));
    assert!(variant_candidates("Mint-Y-Dark", false).contains(&"Mint-Y".to_string()));
    assert!(variant_candidates("Mint-Y-Dark", true).is_empty());
    assert!(variant_candidates("WhiteSur-Light", false).is_empty());
    assert_eq!(Mode::parse("dark"), Mode::Dark);
    assert_eq!(Mode::parse("nonsense"), Mode::Auto);
}

#[test]
fn test_service_list_columns() {
    use crate::core::services::parse_units;
    let text = "a.service      loaded    active   running   Accounts Service\nb.service  not-found inactive dead    b.service\n\n";
    let l = parse_units(text, "system");
    assert_eq!(l.len(), 2);
    assert_eq!((l[0].load.as_str(), l[0].active.as_str(), l[0].sub.as_str()), ("loaded", "active", "running"));
    assert_eq!(l[0].description, "Accounts Service");
    assert_eq!(l[1].active, "inactive");
}

#[test]
fn test_startup_desktop_filter_and_session_parts() {
    use crate::core::startup::{is_session_part, shown_in};
    assert!(shown_in("", "", "X-Cinnamon"));
    assert!(shown_in("GNOME;X-Cinnamon;", "", "X-Cinnamon"));
    assert!(!shown_in("GNOME;Unity;MATE;", "", "X-Cinnamon"));
    assert!(!shown_in("", "KDE;X-Cinnamon;", "X-Cinnamon"));
    assert!(shown_in("MATE;", "", ""), "unknown desktop hides nothing");
    assert!(is_session_part("x.desktop", "/usr/bin/csd-power"));
    assert!(is_session_part("polkit-gnome-authentication-agent-1.desktop", "/usr/lib/agent"));
    assert!(!is_session_part("blueman.desktop", "blueman-applet"));
}

#[test]
fn test_tree_rows_to_drop() {
    use crate::ui::details_tab::rows_to_drop;
    use std::collections::HashMap;
    let placed: HashMap<i32, Option<i32>> =
        [(1, None), (10, Some(1)), (20, Some(10)), (30, Some(1))].into();
    assert!(rows_to_drop(&placed, &placed).is_empty());
    // 10 exits and 20 is adopted by 1: the branch under 10 goes, 1 and 30 stay.
    let wanted: HashMap<i32, Option<i32>> = [(1, None), (20, Some(1)), (30, Some(1))].into();
    let mut gone: Vec<i32> = rows_to_drop(&placed, &wanted).into_iter().collect();
    gone.sort_unstable();
    assert_eq!(gone, vec![10, 20]);
}

#[test]
fn test_theme_leaves_dark_macmint() {
    use crate::ui::theme::variant_candidates;
    for dark_name in ["MacMint-Black", "MacMint-Matte-ff375f", "MacMint-Dark-ff375f"] {
        let light = variant_candidates(dark_name, false);
        assert!(light.contains(&"WhiteSur-Light-solid".to_string()), "{dark_name}");
        assert!(variant_candidates(dark_name, true).is_empty(), "{dark_name}");
    }
    assert_eq!(variant_candidates("MacMint-Light-ff375f", true)[0], "MacMint-Dark-ff375f");
    assert!(variant_candidates("CBlack", false).contains(&"Mint-Y".to_string()));
    assert!(variant_candidates("Mint-Y-Darker-Aqua", false).contains(&"Mint-Y-Aqua".to_string()));
}
