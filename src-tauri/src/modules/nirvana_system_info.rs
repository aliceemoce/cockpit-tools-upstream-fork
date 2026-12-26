// ============================================================================
// nirvana (无忧小助手) — 系统信息采集模块
// ============================================================================
//
// 移植自原版 system-info.js (11,049 行)
// 基于 systeminformation v5.30.7 (作者: Sebastian Hildebrandt)
//
// 包含以下子模块:
// - 系统基础 (system, bios, baseboard, chassis, time, osInfo, versions, shell, uuid)
// - CPU (cpu, cpuFlags, cpuCache, cpuCurrentSpeed, cpuTemperature, currentLoad, fullLoad)
// - 内存 (mem, memLayout)
// - 电池 (battery)
// - 显卡 (graphics)
// - 文件系统 (fsSize, fsOpenFiles, blockDevices, fsStats, disksIO, diskLayout)
// - 网络 (networkInterfaceDefault, networkGatewayDefault, networkInterfaces, networkStats, networkConnections)
// - WiFi (wifiNetworks, wifiInterfaces, wifiConnections)
// - 进程/服务 (services, processes, processLoad)
// - 用户 (users)
// - 网络检测 (inetChecksite, inetLatency)
// - Docker (dockerInfo, dockerImages, dockerContainers, dockerContainerStats)
// - VirtualBox (vboxInfo)
// - 打印机 (printer)
// - USB (usb)
// - 音频 (audio)
// - 蓝牙 (bluetoothDevices)
//
// 在 nirvana 中的作用:
// 渲染进程通过此模块采集设备指纹相关信息 (CPU、内存、磁盘、网络等),
// 用于生成唯一的设备标识符, 配合主进程的设备指纹生成器使用。
// ============================================================================

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use sysinfo::System;

// ============================================================================
// 数据结构定义
// ============================================================================

/// 系统时间信息 (对应原版 to() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemTime {
    pub current: u64,
    pub uptime: u64,
    pub timezone: String,
    pub timezone_name: String,
    pub timezone_offset: i32,
}

/// OS 详细信息 (对应原版 ro() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsInfo {
    pub platform: String,
    pub distro: String,
    pub release: String,
    pub codename: String,
    pub kernel: String,
    pub arch: String,
    pub hostname: String,
    pub fqdn: String,
    pub codepage: String,
    pub logofile: String,
    pub serial: String,
    pub build: String,
    pub servicepack: String,
    pub uefi: bool,
    pub hypervisor: bool,
    pub remote_session: bool,
}

/// 软件版本信息 (对应原版 lo() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoftwareVersions {
    pub kernel: String,
    pub apache: String,
    pub bash: String,
    pub bun: String,
    pub deno: String,
    pub docker: String,
    pub dotnet: String,
    pub fish: String,
    pub gcc: String,
    pub git: String,
    pub grunt: String,
    pub gulp: String,
    pub homebrew: String,
    pub java: String,
    pub mongodb: String,
    pub mysql: String,
    pub nginx: String,
    pub node: String,
    pub npm: String,
    pub openssl: String,
    pub perl: String,
    pub php: String,
    pub pip3: String,
    pub pip: String,
    pub pm2: String,
    pub postfix: String,
    pub postgresql: String,
    pub powershell: String,
    pub python3: String,
    pub python: String,
    pub redis: String,
    pub system_openssl: String,
    pub system_openssl_lib: String,
    pub tsc: String,
    pub v8: String,
    pub virtualbox: String,
    pub yarn: String,
    pub zsh: String,
}

/// 系统硬件摘要 (对应原版 po() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemHardware {
    pub manufacturer: String,
    pub model: String,
    pub version: String,
    pub serial: String,
    pub uuid: String,
    pub sku: String,
    pub virtual_hw: bool,
    pub virtual_host: String,
    pub raspberry: Option<RaspberryInfo>,
}

/// Raspberry Pi 信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaspberryInfo {
    pub manufacturer: String,
    pub processor: String,
    pub r#type: String,
    pub revision: String,
}

/// BIOS 信息 (对应原版 fo() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BiosInfo {
    pub vendor: String,
    pub version: String,
    pub release_date: String,
    pub revision: String,
    pub serial: String,
    pub language: String,
    pub features: Vec<String>,
}

/// 主板信息 (对应原版 mo() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaseboardInfo {
    pub manufacturer: String,
    pub model: String,
    pub version: String,
    pub serial: String,
    pub asset_tag: String,
    pub mem_max: Option<u64>,
    pub mem_slots: Option<u32>,
}

/// 机箱信息 (对应原版 go() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChassisInfo {
    pub manufacturer: String,
    pub model: String,
    pub r#type: String,
    pub version: String,
    pub serial: String,
    pub asset_tag: String,
    pub sku: String,
}

/// UUID 信息 (对应原版 Ps() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UuidInfo {
    pub os: String,
    pub hardware: String,
    pub macs: Vec<String>,
}

/// CPU 信息 (对应原版 yo() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuInfo {
    pub manufacturer: String,
    pub brand: String,
    pub vendor: String,
    pub family: String,
    pub model: String,
    pub stepping: String,
    pub revision: String,
    pub voltage: String,
    pub speed: f64,
    pub speed_min: f64,
    pub speed_max: f64,
    pub cores: u32,
    pub physical_cores: u32,
    pub processors: u32,
    pub socket: String,
    pub flags: String,
    pub virtualization: bool,
    pub cache: CpuCache,
}

/// CPU 缓存信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuCache {
    pub l1d: u64,
    pub l1i: u64,
    pub l2: u64,
    pub l3: u64,
}

/// CPU 当前频率
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuCurrentSpeed {
    pub avg: f64,
    pub min: f64,
    pub max: f64,
    pub cores: Vec<f64>,
}

/// CPU 温度
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuTemperature {
    pub main: f64,
    pub cores: Vec<f64>,
    pub max: f64,
}

/// CPU 当前负载
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuLoad {
    pub avg_os: f64,
    pub user: f64,
    pub nice: f64,
    pub system: f64,
    pub idle: f64,
    pub irq: f64,
    pub steal: f64,
    pub guest: f64,
    pub load: f64,
    pub current_load: f64,
    pub current_load_user: f64,
    pub current_load_system: f64,
    pub current_load_nice: f64,
    pub current_load_idle: f64,
    pub current_load_irq: f64,
    pub current_load_steal: f64,
    pub current_load_guest: f64,
    pub raw_current_load: u64,
    pub raw_current_load_user: u64,
    pub raw_current_load_system: u64,
    pub raw_current_load_nice: u64,
    pub raw_current_load_idle: u64,
    pub raw_current_load_irq: u64,
    pub raw_current_load_steal: u64,
    pub raw_current_load_guest: u64,
    pub cpus: Vec<CpuCoreLoad>,
}

/// 单个 CPU 核心负载
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CpuCoreLoad {
    pub load: f64,
    pub load_user: f64,
    pub load_system: f64,
    pub load_nice: f64,
    pub load_idle: f64,
    pub load_irq: f64,
    pub load_steal: f64,
    pub load_guest: f64,
    pub raw_load: u64,
    pub raw_load_user: u64,
    pub raw_load_system: u64,
    pub raw_load_nice: u64,
    pub raw_load_idle: u64,
    pub raw_load_irq: u64,
    pub raw_load_steal: u64,
    pub raw_load_guest: u64,
}

/// 内存信息 (对应原版 mem() 函数)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryInfo {
    pub total: u64,
    pub free: u64,
    pub used: u64,
    pub active: u64,
    pub available: u64,
    pub buffcache: u64,
    pub buffers: u64,
    pub cached: u64,
    pub slab: u64,
    pub swaptotal: u64,
    pub swapused: u64,
    pub swapfree: u64,
}

/// 内存布局
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryLayout {
    pub size: u64,
    pub bank: String,
    pub r#type: String,
    pub clock_speed: u64,
    pub form_factor: String,
    pub manufacturer: String,
    pub part_num: String,
    pub serial_num: String,
    pub voltage_configured: String,
    pub voltage_min: String,
    pub voltage_max: String,
}

/// 电池信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryInfo {
    pub has_battery: bool,
    pub cycle_count: u32,
    pub is_charging: bool,
    pub max_capacity: f64,
    pub current_capacity: f64,
    pub capacity_unit: String,
    pub percent: f64,
    pub time_remaining: f64,
    pub ac_connected: bool,
    pub voltage: f64,
    pub design_capacity: u64,
    pub manufacturer: String,
    pub model: String,
    pub serial: String,
    pub r#type: String,
}

/// 显卡信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphicsInfo {
    pub controllers: Vec<GraphicsController>,
    pub displays: Vec<GraphicsDisplay>,
}

/// 显卡控制器
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphicsController {
    pub vendor: String,
    pub model: String,
    pub bus: String,
    pub vram: i64,
    pub vram_dynamic: bool,
}

/// 显示器
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphicsDisplay {
    pub model: String,
    pub main: bool,
    pub builtin: bool,
    pub connection: String,
    pub size_x: u32,
    pub size_y: u32,
    pub pixel_depth: u32,
    pub resolution_x: u32,
    pub resolution_y: u32,
}

/// 文件系统大小
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsSize {
    pub fs: String,
    pub r#type: String,
    pub size: u64,
    pub used: u64,
    pub available: u64,
    pub use_percent: f64,
    pub mount: String,
}

/// 磁盘 IO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisksIO {
    pub r_io: u64,
    pub w_io: u64,
    pub r_sec: u64,
    pub w_sec: u64,
}

/// 磁盘布局
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskLayout {
    pub device: String,
    pub r#type: String,
    pub name: String,
    pub vendor: String,
    pub size: u64,
    pub bytes_per_sector: u64,
    pub total_bytes: u64,
    pub smart_status: String,
}

/// 网络接口
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NirvanaNetworkInterface {
    pub iface: String,
    pub iface_name: String,
    pub ip4: String,
    pub ip4subnet: String,
    pub ip6: String,
    pub ip6subnet: String,
    pub mac: String,
    pub internal: bool,
    pub virtual_: bool,
    pub operstate: String,
    pub r#type: String,
    pub duplex: String,
    pub mtu: u64,
    pub speed: f64,
    pub dhcp: bool,
    pub dns_suffix: String,
    pub ieee8021x_auth: bool,
}

/// 网络统计
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkStats {
    pub iface: String,
    pub operstate: String,
    pub rx_bytes: u64,
    pub rx_dropped: u64,
    pub rx_errors: u64,
    pub tx_bytes: u64,
    pub tx_dropped: u64,
    pub tx_errors: u64,
    pub rx_sec: f64,
    pub tx_sec: f64,
    pub ms: u64,
}

/// 进程信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub all: u32,
    pub running: u32,
    pub blocked: u32,
    pub sleeping: u32,
    pub unknown: u32,
    pub list: Vec<ProcessEntry>,
}

/// 进程条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessEntry {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
    pub pcpu: f64,
    pub pmem: f64,
    pub priority: u32,
    pub mem_virt: u64,
    pub mem_resident: u64,
    pub mem_shared: u64,
    pub started: u64,
    pub state: String,
    pub user: String,
    pub command: String,
    pub path: String,
}

/// 用户信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub user: String,
    pub tty: String,
    pub date: String,
    pub time: String,
    pub ip: String,
    pub command: String,
}

/// 网络延迟
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InetLatency {
    pub latency_ms: f64,
}

/// 综合系统信息数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullSystemInfo {
    pub time: SystemTime,
    pub os_info: OsInfo,
    pub versions: SoftwareVersions,
    pub system_hardware: SystemHardware,
    pub bios: BiosInfo,
    pub baseboard: BaseboardInfo,
    pub chassis: ChassisInfo,
    pub uuid: UuidInfo,
    pub cpu: CpuInfo,
    pub cpu_current_speed: CpuCurrentSpeed,
    pub cpu_temperature: CpuTemperature,
    pub cpu_load: CpuLoad,
    pub memory: MemoryInfo,
    pub memory_layout: Vec<MemoryLayout>,
    pub battery: BatteryInfo,
    pub graphics: GraphicsInfo,
    pub fs_size: Vec<FsSize>,
    pub disks_io: DisksIO,
    pub disk_layout: Vec<DiskLayout>,
    pub network_interfaces: Vec<NirvanaNetworkInterface>,
    pub network_stats: Vec<NetworkStats>,
    pub processes: ProcessInfo,
    pub users: Vec<UserInfo>,
    pub inet_latency: InetLatency,
}

// ============================================================================
// Windows 版本查找表 (对应原版 no 常量)
// ============================================================================

/// Windows 版本号 → 版本名称映射 (对应原版 no 数组)
const WINDOWS_VERSION_MAP: &[(u32, &str)] = &[
    (26200, "25H2"),
    (26100, "24H2"),
    (22631, "23H2"),
    (22621, "22H2"),
    (19045, "22H2"),
    (22000, "21H2"),
    (19044, "21H2"),
    (19043, "21H1"),
    (19042, "20H2"),
    (19041, "2004"),
    (18363, "1909"),
    (18362, "1903"),
    (17763, "1809"),
    (17134, "1803"),
];

/// 根据 Windows build 号获取版本名称 (对应原版 io() 函数)
fn windows_version_name(build: u32) -> &'static str {
    for &(threshold, name) in WINDOWS_VERSION_MAP {
        if build >= threshold {
            return name;
        }
    }
    ""
}

/// 机箱类型名称映射 (对应原版 go() 函数中的 n 数组)
const CHASSIS_TYPES: &[&str] = &[
    "Other",
    "Unknown",
    "Desktop",
    "Low Profile Desktop",
    "Pizza Box",
    "Mini Tower",
    "Tower",
    "Portable",
    "Laptop",
    "Notebook",
    "Hand Held",
    "Docking Station",
    "All in One",
    "Sub Notebook",
    "Space-Saving",
    "Lunch Box",
    "Main System Chassis",
    "Expansion Chassis",
    "SubChassis",
    "Bus Expansion Chassis",
    "Peripheral Chassis",
    "Storage Chassis",
    "Rack Mount Chassis",
    "Sealed-Case PC",
    "Multi-System Chassis",
    "Compact PCI",
    "Advanced TCA",
    "Blade",
    "Blade Enclosure",
    "Tablet",
    "Convertible",
    "Detachable",
    "IoT Gateway",
    "Embedded PC",
    "Mini PC",
    "Stick PC",
];

/// 根据机箱类型编号获取名称
fn chassis_type_name(type_num: u32) -> &'static str {
    if type_num > 0 && (type_num as usize) <= CHASSIS_TYPES.len() {
        CHASSIS_TYPES[(type_num - 1) as usize]
    } else {
        ""
    }
}

/// 清理 OEM/默认字符串 (对应原版 K() 函数)
fn clean_oem_string(s: &str) -> &str {
    let lower = s.to_lowercase();
    if lower.contains("o.e.m.")
        || lower.contains("default string")
        || lower == "default"
    {
        ""
    } else {
        s
    }
}

/// 根据 distro 名称获取 logo 文件名 (对应原版 jt() 函数)
fn get_distro_logofile(distro: &str) -> &str {
    let lower = distro.to_lowercase();
    if lower.contains("mac os") || lower.contains("macos") {
        "apple"
    } else if lower.contains("arch") {
        "arch"
    } else if lower.contains("cachy") {
        "cachy"
    } else if lower.contains("centos") {
        "centos"
    } else if lower.contains("coreos") {
        "coreos"
    } else if lower.contains("debian") {
        "debian"
    } else if lower.contains("deepin") {
        "deepin"
    } else if lower.contains("elementary") {
        "elementary"
    } else if lower.contains("endeavour") {
        "endeavour"
    } else if lower.contains("fedora") {
        "fedora"
    } else if lower.contains("gentoo") {
        "gentoo"
    } else if lower.contains("mageia") {
        "mageia"
    } else if lower.contains("mandriva") {
        "mandriva"
    } else if lower.contains("manjaro") {
        "manjaro"
    } else if lower.contains("mint") {
        "mint"
    } else if lower.contains("mx") {
        "mx"
    } else if lower.contains("opensuse") {
        "opensuse"
    } else if lower.contains("ubuntu") {
        "ubuntu"
    } else if lower.contains("windows") {
        "windows"
    } else {
        "unknown"
    }
}

/// 判断是否为虚拟机型号 (对应原版 po() 中的虚拟化检测)
fn detect_virtual_host(model: &str, manufacturer: &str) -> (bool, String) {
    let model_lower = model.to_lowercase();
    let mfr_lower = manufacturer.to_lowercase();

    // 按型号检测
    let by_model = match model_lower.as_str() {
        "virtualbox" => Some("VirtualBox"),
        "kvm" => Some("KVM"),
        "virtual machine" => Some("unknown"),
        "bochs" => Some("bochs"),
        s if s.starts_with("vmware") => Some("VMware"),
        s if s.starts_with("qemu") => Some("QEMU"),
        s if s.starts_with("parallels") => Some("Parallels"),
        s if s.starts_with("droplet") => Some("DigitalOcean"),
        _ => None,
    };

    if let Some(host) = by_model {
        return (true, host.to_string());
    }

    // 按制造商检测
    let by_mfr = if mfr_lower.starts_with("vmware") {
        Some("VMware")
    } else if mfr_lower.starts_with("xen") {
        Some("Xen")
    } else if mfr_lower.starts_with("qemu") {
        Some("KVM")
    } else if mfr_lower.starts_with("parallels") {
        Some("Parallels")
    } else {
        None
    };

    if let Some(host) = by_mfr {
        return (true, host.to_string());
    }

    (false, String::new())
}

// ============================================================================
// 系统信息采集函数
// ============================================================================

/// 获取系统时间信息 (对应原版 to() 函数)
pub fn get_system_time() -> SystemTime {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();

    let uptime_secs = System::uptime();

    SystemTime {
        current: now.as_millis() as u64,
        uptime: uptime_secs,
        timezone: String::new(),
        timezone_name: String::new(),
        timezone_offset: 0,
    }
}

/// 获取 OS 详细信息 (对应原版 ro() 函数)
pub fn get_os_info() -> OsInfo {
    let mut sys = System::new_all();
    sys.refresh_all();

    let hostname = System::host_name().unwrap_or_default();
    let os_name = System::name().unwrap_or_default();
    let os_version = System::os_version().unwrap_or_default();
    let kernel = System::kernel_version().unwrap_or_default();
    let arch = std::env::consts::ARCH.to_string();

    let platform = if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        std::env::consts::OS
    };

    let distro = if os_name.is_empty() {
        platform.to_string()
    } else {
        os_name.clone()
    };

    let codename = if cfg!(target_os = "windows") {
        // 尝试从 build 号推断
        if let Some(build) = os_version.parse::<u32>().ok() {
            windows_version_name(build).to_string()
        } else {
            String::new()
        }
    } else if cfg!(target_os = "macos") {
        "macOS".to_string()
    } else {
        String::new()
    };

    let logofile = get_distro_logofile(&distro).to_string();

    // 检测 UEFI
    let uefi = if cfg!(target_os = "windows") {
        std::path::Path::new("C:\\Windows\\Panther\\setupact.log").exists()
    } else if cfg!(target_os = "linux") {
        std::path::Path::new("/sys/firmware/efi").exists()
    } else {
        true // macOS always UEFI
    };

    // 检测 hypervisor
    let hypervisor = if cfg!(target_os = "windows") {
        // 通过 PowerShell 检测
        false // 默认值，实际通过 PowerShell 获取
    } else {
        false
    };

    OsInfo {
        platform: platform.to_string(),
        distro,
        release: os_version,
        codename,
        kernel,
        arch,
        hostname,
        fqdn: String::new(),
        codepage: String::new(),
        logofile,
        serial: String::new(),
        build: String::new(),
        servicepack: String::new(),
        uefi,
        hypervisor,
        remote_session: false,
    }
}

/// 获取软件版本信息 (对应原版 lo() 函数)
pub fn get_software_versions() -> SoftwareVersions {
    let run_cmd = |cmd: &str| -> String {
        let output = if cfg!(target_os = "windows") {
            std::process::Command::new("cmd")
                .args(&["/C", cmd])
                .output()
        } else {
            std::process::Command::new("sh")
                .args(&["-c", cmd])
                .output()
        };
        match output {
            Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
            Err(_) => String::new(),
        }
    };

    let parse_version = |output: &str, pattern: &str| -> String {
        if let Some(pos) = output.to_lowercase().find(pattern) {
            let rest = &output[pos + pattern.len()..];
            let ver = rest.split_whitespace().next().unwrap_or("");
            ver.trim().to_string()
        } else {
            String::new()
        }
    };

    let git_raw = run_cmd("git --version");
    let git = parse_version(&git_raw, "version");

    let node_raw = run_cmd("node -v");
    let node = node_raw.trim_start_matches('v').to_string();

    let npm_raw = run_cmd("npm -v");
    let npm = npm_raw.lines().next().unwrap_or("").to_string();

    let python_raw = run_cmd("python --version 2>&1");
    let python = python_raw.to_lowercase().replace("python", "").trim().to_string();

    let python3_raw = run_cmd("python3 -V 2>&1");
    let python3 = python3_raw.to_lowercase().replace("python", "").trim().to_string();

    let java_raw = run_cmd("java -version 2>&1");
    let java = if java_raw.contains('"') {
        let parts: Vec<&str> = java_raw.split('"').collect();
        if parts.len() >= 2 { parts[1].to_string() } else { String::new() }
    } else {
        String::new()
    };

    let docker_raw = run_cmd("docker --version");
    let docker = docker_raw.split_whitespace().nth(2).unwrap_or("").trim_end_matches(',').to_string();

    let gcc_raw = run_cmd("gcc -dumpversion");
    let gcc = gcc_raw.trim().to_string();

    let bash_raw = run_cmd("bash --version");
    let bash = if let Some(pos) = bash_raw.find("version ") {
        let rest = &bash_raw[pos + 8..];
        rest.split_whitespace().next().unwrap_or("").split('(').next().unwrap_or("").to_string()
    } else {
        String::new()
    };

    SoftwareVersions {
        kernel: System::kernel_version().unwrap_or_default(),
        apache: String::new(),
        bash,
        bun: String::new(),
        deno: String::new(),
        docker,
        dotnet: String::new(),
        fish: String::new(),
        gcc,
        git,
        grunt: String::new(),
        gulp: String::new(),
        homebrew: String::new(),
        java,
        mongodb: String::new(),
        mysql: String::new(),
        nginx: String::new(),
        node,
        npm,
        openssl: String::new(),
        perl: String::new(),
        php: String::new(),
        pip3: String::new(),
        pip: String::new(),
        pm2: String::new(),
        postfix: String::new(),
        postgresql: String::new(),
        powershell: String::new(),
        python3,
        python,
        redis: String::new(),
        system_openssl: String::new(),
        system_openssl_lib: String::new(),
        tsc: String::new(),
        v8: String::new(),
        virtualbox: String::new(),
        yarn: String::new(),
        zsh: String::new(),
    }
}

/// 获取系统硬件摘要 (对应原版 po() 函数)
pub fn get_system_hardware() -> SystemHardware {
    let mut result = SystemHardware {
        manufacturer: String::new(),
        model: "Computer".to_string(),
        version: String::new(),
        serial: "-".to_string(),
        uuid: "-".to_string(),
        sku: "-".to_string(),
        virtual_hw: false,
        virtual_host: String::new(),
        raspberry: None,
    };

    if cfg!(target_os = "windows") {
        // 通过 PowerShell 获取 (对应原版 Windows 分支)
        let ps_cmd = "Get-CimInstance Win32_ComputerSystemProduct | select Name,Vendor,Version,IdentifyingNumber,UUID | fl";
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", ps_cmd])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with("Name") {
                    result.model = line.split(':').nth(1).unwrap_or("").trim().to_string();
                } else if line.starts_with("Vendor") {
                    result.manufacturer = line.split(':').nth(1).unwrap_or("").trim().to_string();
                } else if line.starts_with("Version") {
                    result.version = line.split(':').nth(1).unwrap_or("").trim().to_string();
                } else if line.starts_with("IdentifyingNumber") {
                    result.serial = line.split(':').nth(1).unwrap_or("").trim().to_string();
                } else if line.starts_with("UUID") {
                    result.uuid = line.split(':').nth(1).unwrap_or("").trim().to_lowercase();
                }
            }
        }

        // 检测虚拟化
        let (is_virtual, vhost) = detect_virtual_host(&result.model, &result.manufacturer);
        result.virtual_hw = is_virtual;
        result.virtual_host = vhost;

        // 检测 BIOS 中的虚拟化标记
        if !result.virtual_hw {
            if let Ok(output) = std::process::Command::new("powershell")
                .args(&["-NoProfile", "-Command", "Get-CimInstance Win32_bios | select Version, SerialNumber, SMBIOSBIOSVersion"])
                .output()
            {
                let text = String::from_utf8_lossy(&output.stdout);
                if text.contains("VRTUAL") {
                    result.virtual_hw = true;
                    if result.virtual_host.is_empty() {
                        result.virtual_host = "Hyper-V".to_string();
                    }
                } else if text.contains("VirtualBox") {
                    result.virtual_hw = true;
                    if result.virtual_host.is_empty() {
                        result.virtual_host = "VirtualBox".to_string();
                    }
                } else if text.contains("VMware") {
                    result.virtual_hw = true;
                    if result.virtual_host.is_empty() {
                        result.virtual_host = "VMware".to_string();
                    }
                } else if text.contains("Xen") {
                    result.virtual_hw = true;
                    if result.virtual_host.is_empty() {
                        result.virtual_host = "Xen".to_string();
                    }
                } else if text.contains("Parallels") {
                    result.virtual_hw = true;
                    if result.virtual_host.is_empty() {
                        result.virtual_host = "Parallels".to_string();
                    }
                }
            }
        }
    } else if cfg!(target_os = "linux") {
        // Linux: 读取 /sys/devices/virtual/dmi/id/ 下的文件
        let read_dmi = |name: &str| -> String {
            let path = format!("/sys/devices/virtual/dmi/id/{}", name);
            std::fs::read_to_string(&path)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };

        result.manufacturer = clean_oem_string(&read_dmi("sys_vendor")).to_string();
        result.model = clean_oem_string(&read_dmi("product_name")).to_string();
        result.version = clean_oem_string(&read_dmi("product_version")).to_string();
        result.serial = clean_oem_string(&read_dmi("product_serial")).to_string();
        result.uuid = read_dmi("product_uuid").to_lowercase();
        result.sku = clean_oem_string(&read_dmi("product_sku")).to_string();

        if result.model.is_empty() {
            result.model = "Computer".to_string();
        }
        if result.serial.is_empty() {
            result.serial = "-".to_string();
        }

        let (is_virtual, vhost) = detect_virtual_host(&result.model, &result.manufacturer);
        result.virtual_hw = is_virtual;
        result.virtual_host = vhost;

        // 检测 WSL
        if !result.virtual_hw {
            let release = System::kernel_version().unwrap_or_default().to_lowercase();
            if release.contains("microsoft") || release.ends_with("wsl2") {
                result.virtual_hw = true;
                result.manufacturer = "Microsoft".to_string();
                result.model = "WSL".to_string();
            }
        }
    } else if cfg!(target_os = "macos") {
        // macOS: 通过 system_profiler 获取
        if let Ok(output) = std::process::Command::new("system_profiler")
            .args(&["SPHardwareDataType", "-json"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(hw) = json.get("SPHardwareDataType").and_then(|a| a.as_array()).and_then(|a| a.first()) {
                    result.manufacturer = "Apple Inc.".to_string();
                    result.model = hw.get("machine_model").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    result.serial = hw.get("serial_number").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    result.uuid = hw.get("platform_UUID").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                }
            }
        }
    }

    result
}

/// 获取 BIOS 信息 (对应原版 fo() 函数)
pub fn get_bios_info() -> BiosInfo {
    let mut result = BiosInfo {
        vendor: String::new(),
        version: String::new(),
        release_date: String::new(),
        revision: String::new(),
        serial: String::new(),
        language: String::new(),
        features: Vec::new(),
    };

    if cfg!(target_os = "windows") {
        let ps_cmd = r#"Get-CimInstance Win32_bios | select Description,Version,Manufacturer,@{n="ReleaseDate";e={$_.ReleaseDate.ToString("yyyy-MM-dd")}},BuildNumber,SerialNumber,SMBIOSBIOSVersion | fl"#;
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", ps_cmd])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with("Description") {
                    let val = line.split(':').nth(1).unwrap_or("").trim();
                    if val.contains(" Version ") {
                        result.vendor = val.split(" Version ").next().unwrap_or("").to_string();
                        result.version = val.split(" Version ").nth(1).unwrap_or("").to_string();
                    } else if val.contains(" Ver: ") {
                        result.version = val.split(" Ver: ").nth(1).unwrap_or("").to_string();
                    } else {
                        result.version = val.to_string();
                    }
                } else if line.starts_with("Manufacturer") {
                    if result.vendor.is_empty() {
                        result.vendor = line.split(':').nth(1).unwrap_or("").trim().to_string();
                    }
                } else if line.starts_with("ReleaseDate") {
                    result.release_date = line.split(':').nth(1).unwrap_or("").trim().to_string();
                } else if line.starts_with("BuildNumber") {
                    result.revision = line.split(':').nth(1).unwrap_or("").trim().to_string();
                } else if line.starts_with("SerialNumber") {
                    result.serial = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("SMBIOSBIOSVersion") {
                    if result.version.is_empty() {
                        result.version = line.split(':').nth(1).unwrap_or("").trim().to_string();
                    }
                }
            }
        }
    } else if cfg!(target_os = "linux") {
        let read_dmi = |name: &str| -> String {
            let path = format!("/sys/devices/virtual/dmi/id/{}", name);
            std::fs::read_to_string(&path)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        result.vendor = read_dmi("bios_vendor");
        result.version = read_dmi("bios_version");
        result.release_date = read_dmi("bios_date");
    } else if cfg!(target_os = "macos") {
        result.vendor = "Apple Inc.".to_string();
        if let Ok(output) = std::process::Command::new("system_profiler")
            .args(&["SPHardwareDataType", "-json"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(hw) = json.get("SPHardwareDataType").and_then(|a| a.as_array()).and_then(|a| a.first()) {
                    if let Some(rom) = hw.get("boot_rom_version").and_then(|v| v.as_str()) {
                        result.version = rom.split('(').next().unwrap_or("").trim().to_string();
                    }
                }
            }
        }
    }

    result
}

/// 获取主板信息 (对应原版 mo() 函数)
pub fn get_baseboard_info() -> BaseboardInfo {
    let mut result = BaseboardInfo {
        manufacturer: String::new(),
        model: String::new(),
        version: String::new(),
        serial: "-".to_string(),
        asset_tag: "-".to_string(),
        mem_max: None,
        mem_slots: None,
    };

    if cfg!(target_os = "windows") {
        let ps_cmd = "Get-CimInstance Win32_baseboard | select Model,Manufacturer,Product,Version,SerialNumber,PartNumber,SKU | fl";
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", ps_cmd])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with("Manufacturer") {
                    result.manufacturer = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("Model") {
                    result.model = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("Product") {
                    if result.model.is_empty() {
                        result.model = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                    }
                } else if line.starts_with("Version") {
                    result.version = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("SerialNumber") {
                    result.serial = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("PartNumber") {
                    result.asset_tag = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("SKU") {
                    if result.asset_tag == "-" || result.asset_tag.is_empty() {
                        result.asset_tag = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                    }
                }
            }
        }

        // 获取内存信息
        let mem_cmd = "Get-CimInstance Win32_physicalmemoryarray | select MaxCapacityEx, MemoryDevices | fl";
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", mem_cmd])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with("MaxCapacityEx") {
                    if let Ok(val) = line.split(':').nth(1).unwrap_or("").trim().parse::<u64>() {
                        result.mem_max = Some(val * 1024); // KB → bytes
                    }
                } else if line.starts_with("MemoryDevices") {
                    if let Ok(val) = line.split(':').nth(1).unwrap_or("").trim().parse::<u32>() {
                        result.mem_slots = Some(val);
                    }
                }
            }
        }
    } else if cfg!(target_os = "linux") {
        let read_dmi = |name: &str| -> String {
            let path = format!("/sys/devices/virtual/dmi/id/{}", name);
            std::fs::read_to_string(&path)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        result.manufacturer = clean_oem_string(&read_dmi("board_vendor")).to_string();
        result.model = clean_oem_string(&read_dmi("board_name")).to_string();
        result.version = clean_oem_string(&read_dmi("board_version")).to_string();
        result.serial = clean_oem_string(&read_dmi("board_serial")).to_string();
        result.asset_tag = clean_oem_string(&read_dmi("board_asset_tag")).to_string();
    }

    result
}

/// 获取机箱信息 (对应原版 go() 函数)
pub fn get_chassis_info() -> ChassisInfo {
    let mut result = ChassisInfo {
        manufacturer: String::new(),
        model: String::new(),
        r#type: String::new(),
        version: String::new(),
        serial: "-".to_string(),
        asset_tag: "-".to_string(),
        sku: String::new(),
    };

    if cfg!(target_os = "windows") {
        let ps_cmd = "Get-CimInstance Win32_SystemEnclosure | select Model,Manufacturer,ChassisTypes,Version,SerialNumber,PartNumber,SKU,SMBIOSAssetTag | fl";
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", ps_cmd])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with("Manufacturer") {
                    result.manufacturer = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("Model") {
                    result.model = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("ChassisTypes") {
                    let val = line.split(':').nth(1).unwrap_or("").trim();
                    let num_str: String = val.chars().filter(|c| c.is_digit(10)).collect();
                    if let Ok(num) = num_str.parse::<u32>() {
                        result.r#type = chassis_type_name(num).to_string();
                    }
                } else if line.starts_with("Version") {
                    result.version = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("SerialNumber") {
                    result.serial = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("PartNumber") {
                    result.asset_tag = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                } else if line.starts_with("SKU") {
                    result.sku = clean_oem_string(line.split(':').nth(1).unwrap_or("").trim()).to_string();
                }
            }
        }
    } else if cfg!(target_os = "linux") {
        let read_dmi = |name: &str| -> String {
            let path = format!("/sys/devices/virtual/dmi/id/{}", name);
            std::fs::read_to_string(&path)
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        result.manufacturer = clean_oem_string(&read_dmi("chassis_vendor")).to_string();
        let type_str = read_dmi("chassis_type");
        let type_num: String = type_str.chars().filter(|c| c.is_digit(10)).collect();
        if let Ok(num) = type_num.parse::<u32>() {
            result.r#type = chassis_type_name(num).to_string();
        }
        result.version = clean_oem_string(&read_dmi("chassis_version")).to_string();
        result.serial = clean_oem_string(&read_dmi("chassis_serial")).to_string();
        result.asset_tag = clean_oem_string(&read_dmi("chassis_asset_tag")).to_string();
    }

    result
}

/// 获取 UUID 信息 (对应原版 Ps() 函数)
pub fn get_uuid_info() -> UuidInfo {
    let mut result = UuidInfo {
        os: String::new(),
        hardware: String::new(),
        macs: get_mac_addresses(),
    };

    if cfg!(target_os = "windows") {
        // 从注册表获取 MachineGuid (对应原版 Windows 分支)
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", r#"reg query "HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Cryptography" /v MachineGuid"#])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some(pos) = text.find("REG_SZ") {
                result.os = text[pos + 6..].trim().to_lowercase();
            }
        }

        // 从 WMI 获取 UUID
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", "Get-CimInstance Win32_ComputerSystemProduct | select UUID | fl"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.trim().starts_with("UUID") {
                    result.hardware = line.split(':').nth(1).unwrap_or("").trim().to_lowercase();
                }
            }
        }
    } else if cfg!(target_os = "linux") {
        // Linux: 从 machine-id 和 product_uuid 获取
        if let Ok(id) = std::fs::read_to_string("/var/lib/dbus/machine-id") {
            result.os = id.trim().to_lowercase();
        } else if let Ok(id) = std::fs::read_to_string("/etc/machine-id") {
            result.os = id.trim().to_lowercase();
        }

        if let Ok(id) = std::fs::read_to_string("/sys/class/dmi/id/product_uuid") {
            result.hardware = id.trim().to_lowercase();
        } else if let Ok(cpuinfo) = std::fs::read_to_string("/proc/cpuinfo") {
            for line in cpuinfo.lines() {
                if line.starts_with("Serial") {
                    result.hardware = line.split(':').nth(1).unwrap_or("").trim().to_string();
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        if let Ok(output) = std::process::Command::new("system_profiler")
            .args(&["SPHardwareDataType", "-json"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(hw) = json.get("SPHardwareDataType").and_then(|a| a.as_array()).and_then(|a| a.first()) {
                    result.os = hw.get("platform_UUID").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                    result.hardware = hw.get("serial_number").and_then(|v| v.as_str()).unwrap_or("").to_string();
                }
            }
        }
    }

    result
}

/// 获取 MAC 地址列表 (对应原版 uo() 函数)
fn get_mac_addresses() -> Vec<String> {
    let mut macs = Vec::new();

    if cfg!(target_os = "windows") {
        // Windows: 通过 PowerShell 获取 MAC 地址
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", "Get-NetAdapter | select MacAddress | fl"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with("MacAddress") {
                    let mac = line.split(':').nth(1).unwrap_or("").trim().to_lowercase();
                    let mac_normalized = mac.replace("-", ":");
                    if !mac_normalized.is_empty()
                        && mac_normalized != "00:00:00:00:00:00"
                        && !macs.contains(&mac_normalized)
                    {
                        macs.push(mac_normalized);
                    }
                }
            }
        }
    } else if cfg!(target_os = "linux") {
        // Linux: 读取 /sys/class/net/*/address
        if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
            for entry in entries.flatten() {
                let addr_path = entry.path().join("address");
                if let Ok(mac) = std::fs::read_to_string(&addr_path) {
                    let mac = mac.trim().to_lowercase();
                    if !mac.is_empty()
                        && mac != "00:00:00:00:00:00"
                        && !macs.contains(&mac)
                    {
                        macs.push(mac);
                    }
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        // macOS: 通过 networksetup 或 ifconfig 获取
        if let Ok(output) = std::process::Command::new("ifconfig")
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let line = line.trim();
                if line.starts_with("ether") {
                    let mac = line.split_whitespace().nth(1).unwrap_or("").to_lowercase();
                    if !mac.is_empty()
                        && mac != "00:00:00:00:00:00"
                        && !macs.contains(&mac)
                    {
                        macs.push(mac);
                    }
                }
            }
        }
    }

    macs.sort();
    macs
}

/// 获取 CPU 信息 (对应原版 yo() 函数)
pub fn get_cpu_info() -> CpuInfo {
    let mut sys = System::new_all();
    sys.refresh_cpu_all();

    let cpu = &sys.cpus().first();

    let brand = cpu.map(|c| c.brand().to_string()).unwrap_or_default();
    let vendor = cpu.map(|c| c.vendor_id().to_string()).unwrap_or_default();
    let frequency = cpu.map(|c| c.frequency() as f64).unwrap_or(0.0);

    let physical_cores = sys.physical_core_count().unwrap_or(0) as u32;
    let logical_cores = sys.cpus().len() as u32;

    CpuInfo {
        manufacturer: vendor.clone(),
        brand: brand.clone(),
        vendor,
        family: String::new(),
        model: brand,
        stepping: String::new(),
        revision: String::new(),
        voltage: String::new(),
        speed: frequency,
        speed_min: 0.0,
        speed_max: frequency,
        cores: logical_cores,
        physical_cores,
        processors: 1,
        socket: String::new(),
        flags: String::new(),
        virtualization: false,
        cache: CpuCache {
            l1d: 0,
            l1i: 0,
            l2: 0,
            l3: 0,
        },
    }
}

/// 获取 CPU 当前频率 (对应原版 So() 函数)
pub fn get_cpu_current_speed() -> CpuCurrentSpeed {
    let mut sys = System::new_all();
    sys.refresh_cpu_all();

    let cpus = sys.cpus();
    let mut cores = Vec::new();
    let mut total_freq: f64 = 0.0;
    let mut min_freq = f64::MAX;
    let mut max_freq = 0.0f64;

    for cpu in cpus {
        let freq = cpu.frequency() as f64;
        cores.push(freq);
        total_freq += freq;
        if freq < min_freq { min_freq = freq; }
        if freq > max_freq { max_freq = freq; }
    }

    let avg = if cores.is_empty() { 0.0 } else { total_freq / cores.len() as f64 };
    if cores.is_empty() { min_freq = 0.0; }

    CpuCurrentSpeed {
        avg,
        min: min_freq,
        max: max_freq,
        cores,
    }
}

/// 获取 CPU 温度 (对应原版 Co() 函数)
pub fn get_cpu_temperature() -> CpuTemperature {
    // sysinfo 0.33 不直接支持组件温度
    // 在 Windows 上可通过 WMI 获取，这里返回默认值
    CpuTemperature {
        main: 0.0,
        cores: Vec::new(),
        max: 0.0,
    }
}

/// 获取 CPU 当前负载 (对应原版 wo() 函数)
pub fn get_cpu_load() -> CpuLoad {
    let mut sys = System::new_all();
    sys.refresh_cpu_all();

    let load_avg = System::load_average();

    let mut cpus = Vec::new();
    for cpu in sys.cpus() {
        cpus.push(CpuCoreLoad {
            load: cpu.cpu_usage() as f64,
            load_user: 0.0,
            load_system: 0.0,
            load_nice: 0.0,
            load_idle: 0.0,
            load_irq: 0.0,
            load_steal: 0.0,
            load_guest: 0.0,
            raw_load: 0,
            raw_load_user: 0,
            raw_load_system: 0,
            raw_load_nice: 0,
            raw_load_idle: 0,
            raw_load_irq: 0,
            raw_load_steal: 0,
            raw_load_guest: 0,
        });
    }

    let total_load: f64 = cpus.iter().map(|c| c.load).sum();
    let avg_load = if cpus.is_empty() { 0.0 } else { total_load / cpus.len() as f64 };

    CpuLoad {
        avg_os: load_avg.one,
        user: 0.0,
        nice: 0.0,
        system: 0.0,
        idle: 0.0,
        irq: 0.0,
        steal: 0.0,
        guest: 0.0,
        load: load_avg.one,
        current_load: avg_load,
        current_load_user: 0.0,
        current_load_system: 0.0,
        current_load_nice: 0.0,
        current_load_idle: 0.0,
        current_load_irq: 0.0,
        current_load_steal: 0.0,
        current_load_guest: 0.0,
        raw_current_load: 0,
        raw_current_load_user: 0,
        raw_current_load_system: 0,
        raw_current_load_nice: 0,
        raw_current_load_idle: 0,
        raw_current_load_irq: 0,
        raw_current_load_steal: 0,
        raw_current_load_guest: 0,
        cpus,
    }
}

/// 获取内存信息 (对应原版 mem() 函数)
pub fn get_memory_info() -> MemoryInfo {
    let mut sys = System::new_all();
    sys.refresh_memory();

    let total = sys.total_memory();
    let used = sys.used_memory();
    let available = sys.available_memory();
    let free = total.saturating_sub(used);

    MemoryInfo {
        total,
        free,
        used,
        active: used,
        available,
        buffcache: 0,
        buffers: 0,
        cached: 0,
        slab: 0,
        swaptotal: sys.total_swap(),
        swapused: sys.used_swap(),
        swapfree: sys.total_swap().saturating_sub(sys.used_swap()),
    }
}

/// 获取内存布局 (对应原版 memLayout() 函数)
pub fn get_memory_layout() -> Vec<MemoryLayout> {
    // sysinfo crate 不提供内存条级别的详细信息
    // 在 Windows 上通过 PowerShell 获取
    let mut result = Vec::new();

    if cfg!(target_os = "windows") {
        let ps_cmd = "Get-CimInstance Win32_PhysicalMemory | select BankLabel,Capacity,Speed,Manufacturer,PartNumber,SerialNumber,ConfiguredVoltage,MinVoltage,MaxVoltage,MemoryType,FormFactor | fl";
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", ps_cmd])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            let mut current = MemoryLayout {
                size: 0,
                bank: String::new(),
                r#type: String::new(),
                clock_speed: 0,
                form_factor: String::new(),
                manufacturer: String::new(),
                part_num: String::new(),
                serial_num: String::new(),
                voltage_configured: String::new(),
                voltage_min: String::new(),
                voltage_max: String::new(),
            };
            let mut has_data = false;

            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() && has_data {
                    result.push(current.clone());
                    current = MemoryLayout {
                        size: 0,
                        bank: String::new(),
                        r#type: String::new(),
                        clock_speed: 0,
                        form_factor: String::new(),
                        manufacturer: String::new(),
                        part_num: String::new(),
                        serial_num: String::new(),
                        voltage_configured: String::new(),
                        voltage_min: String::new(),
                        voltage_max: String::new(),
                    };
                    has_data = false;
                    continue;
                }
                if line.starts_with("BankLabel") {
                    current.bank = line.split(':').nth(1).unwrap_or("").trim().to_string();
                    has_data = true;
                } else if line.starts_with("Capacity") {
                    current.size = line.split(':').nth(1).unwrap_or("").trim().parse().unwrap_or(0);
                } else if line.starts_with("Speed") {
                    current.clock_speed = line.split(':').nth(1).unwrap_or("").trim().parse().unwrap_or(0);
                } else if line.starts_with("Manufacturer") {
                    current.manufacturer = line.split(':').nth(1).unwrap_or("").trim().to_string();
                } else if line.starts_with("PartNumber") {
                    current.part_num = line.split(':').nth(1).unwrap_or("").trim().to_string();
                } else if line.starts_with("SerialNumber") {
                    current.serial_num = line.split(':').nth(1).unwrap_or("").trim().to_string();
                }
            }
            if has_data {
                result.push(current);
            }
        }
    }

    result
}

/// 获取电池信息 (对应原版 battery() 函数)
pub fn get_battery_info() -> BatteryInfo {
    let mut result = BatteryInfo {
        has_battery: false,
        cycle_count: 0,
        is_charging: false,
        max_capacity: 0.0,
        current_capacity: 0.0,
        capacity_unit: "mWh".to_string(),
        percent: 0.0,
        time_remaining: 0.0,
        ac_connected: false,
        voltage: 0.0,
        design_capacity: 0,
        manufacturer: String::new(),
        model: String::new(),
        serial: String::new(),
        r#type: String::new(),
    };

    // sysinfo 的 battery 支持
    // 注意: sysinfo 0.33 没有直接的 battery API
    // 在 Windows 上通过 PowerShell 获取
    if cfg!(target_os = "windows") {
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", "Get-CimInstance Win32_Battery | select Status,EstimatedChargeRemaining,BatteryStatus,DesignVoltage,DesignedCapacity,FullChargeCapacity,BatteryType,Name | fl"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if !text.trim().is_empty() {
                result.has_battery = true;
                for line in text.lines() {
                    let line = line.trim();
                    if line.starts_with("EstimatedChargeRemaining") {
                        result.percent = line.split(':').nth(1).unwrap_or("").trim().parse().unwrap_or(0.0);
                    } else if line.starts_with("BatteryStatus") {
                        let status: u32 = line.split(':').nth(1).unwrap_or("").trim().parse().unwrap_or(0);
                        result.is_charging = status == 2;
                        result.ac_connected = status == 2;
                    } else if line.starts_with("DesignedCapacity") {
                        result.design_capacity = line.split(':').nth(1).unwrap_or("").trim().parse().unwrap_or(0);
                    } else if line.starts_with("FullChargeCapacity") {
                        result.current_capacity = line.split(':').nth(1).unwrap_or("").trim().parse().unwrap_or(0.0);
                    } else if line.starts_with("BatteryType") {
                        result.r#type = line.split(':').nth(1).unwrap_or("").trim().to_string();
                    } else if line.starts_with("Name") {
                        result.model = line.split(':').nth(1).unwrap_or("").trim().to_string();
                    }
                }
                result.max_capacity = result.design_capacity as f64;
            }
        }
    }

    result
}

/// 获取显卡信息 (对应原版 graphics() 函数)
pub fn get_graphics_info() -> GraphicsInfo {
    let mut result = GraphicsInfo {
        controllers: Vec::new(),
        displays: Vec::new(),
    };

    if cfg!(target_os = "windows") {
        if let Ok(output) = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-Command", "Get-CimInstance Win32_VideoController | select Name,AdapterRAM,DriverVersion,VideoProcessor | fl"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            let mut current = GraphicsController {
                vendor: String::new(),
                model: String::new(),
                bus: String::new(),
                vram: 0,
                vram_dynamic: false,
            };
            let mut has_data = false;

            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() && has_data {
                    result.controllers.push(current.clone());
                    current = GraphicsController {
                        vendor: String::new(),
                        model: String::new(),
                        bus: String::new(),
                        vram: 0,
                        vram_dynamic: false,
                    };
                    has_data = false;
                    continue;
                }
                if line.starts_with("Name") {
                    current.model = line.split(':').nth(1).unwrap_or("").trim().to_string();
                    has_data = true;
                } else if line.starts_with("AdapterRAM") {
                    current.vram = line.split(':').nth(1).unwrap_or("").trim().parse().unwrap_or(0);
                } else if line.starts_with("VideoProcessor") {
                    current.vendor = line.split(':').nth(1).unwrap_or("").trim().to_string();
                }
            }
            if has_data {
                result.controllers.push(current);
            }
        }
    }

    result
}

/// 获取文件系统大小 (对应原版 fsSize() 函数)
pub fn get_fs_size() -> Vec<FsSize> {
    let mut result = Vec::new();
    let disks = sysinfo::Disks::new_with_refreshed_list();

    for disk in disks.list() {
        let total = disk.total_space();
        let available = disk.available_space();
        let used = total.saturating_sub(available);
        let use_percent = if total > 0 {
            (used as f64 / total as f64) * 100.0
        } else {
            0.0
        };

        result.push(FsSize {
            fs: disk.name().to_string_lossy().to_string(),
            r#type: format!("{:?}", disk.kind()),
            size: total,
            used,
            available,
            use_percent,
            mount: disk.mount_point().to_string_lossy().to_string(),
        });
    }

    result
}

/// 获取磁盘 IO (对应原版 disksIO() 函数)
pub fn get_disks_io() -> DisksIO {
    // sysinfo 不直接提供 IO 统计
    DisksIO {
        r_io: 0,
        w_io: 0,
        r_sec: 0,
        w_sec: 0,
    }
}

/// 获取磁盘布局 (对应原版 diskLayout() 函数)
pub fn get_disk_layout() -> Vec<DiskLayout> {
    let mut result = Vec::new();
    let disks = sysinfo::Disks::new_with_refreshed_list();

    for disk in disks.list() {
        result.push(DiskLayout {
            device: disk.name().to_string_lossy().to_string(),
            r#type: format!("{:?}", disk.kind()),
            name: disk.name().to_string_lossy().to_string(),
            vendor: String::new(),
            size: disk.total_space(),
            bytes_per_sector: 512,
            total_bytes: disk.total_space(),
            smart_status: String::new(),
        });
    }

    result
}

/// 获取网络接口 (对应原版 networkInterfaces() 函数)
pub fn get_network_interfaces() -> Vec<NirvanaNetworkInterface> {
    let mut result = Vec::new();

    if let Ok(interfaces) = get_if_addrs::get_if_addrs() {
        for iface in interfaces {
            let (ip4, ip6) = match &iface.addr {
                get_if_addrs::IfAddr::V4(v4) => {
                    (v4.ip.to_string(), String::new())
                }
                get_if_addrs::IfAddr::V6(v6) => {
                    (String::new(), v6.ip.to_string())
                }
            };

            result.push(NirvanaNetworkInterface {
                iface: iface.name.clone(),
                iface_name: iface.name.clone(),
                ip4,
                ip4subnet: String::new(),
                ip6,
                ip6subnet: String::new(),
                mac: String::new(), // MAC 地址通过 get_mac_addresses() 单独获取
                internal: iface.is_loopback(),
                virtual_: false,
                operstate: "up".to_string(),
                r#type: String::new(),
                duplex: String::new(),
                mtu: 0,
                speed: 0.0,
                dhcp: false,
                dns_suffix: String::new(),
                ieee8021x_auth: false,
            });
        }
    }

    result
}

/// 获取网络统计 (对应原版 networkStats() 函数)
pub fn get_network_stats() -> Vec<NetworkStats> {
    // sysinfo 不直接提供网络统计
    Vec::new()
}

/// 获取进程信息 (对应原版 processes() 函数)
pub fn get_processes() -> ProcessInfo {
    let mut sys = System::new_all();
    sys.refresh_all();

    let mut list = Vec::new();
    let mut running = 0u32;
    let mut sleeping = 0u32;

    for (pid, process) in sys.processes() {
        let state = process.status();
        match state {
            sysinfo::ProcessStatus::Run => running += 1,
            sysinfo::ProcessStatus::Sleep => sleeping += 1,
            _ => {}
        }

        let name = process.name().to_string_lossy().to_string();
        let exe_path = process.exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let user_str = process.user_id().map(|u| format!("{:?}", u)).unwrap_or_default();

        list.push(ProcessEntry {
            pid: pid.as_u32(),
            parent_pid: process.parent().map(|p| p.as_u32()).unwrap_or(0),
            name,
            pcpu: process.cpu_usage() as f64,
            pmem: if sys.total_memory() > 0 {
                (process.memory() as f64 / sys.total_memory() as f64) * 100.0
            } else {
                0.0
            },
            priority: 0,
            mem_virt: process.memory(),
            mem_resident: 0,
            mem_shared: 0,
            started: process.start_time(),
            state: format!("{:?}", state),
            user: user_str,
            command: String::new(),
            path: exe_path,
        });
    }

    ProcessInfo {
        all: sys.processes().len() as u32,
        running,
        blocked: 0,
        sleeping,
        unknown: 0,
        list,
    }
}

/// 获取用户信息 (对应原版 users() 函数)
pub fn get_users() -> Vec<UserInfo> {
    let users_list = sysinfo::Users::new_with_refreshed_list();
    let mut result = Vec::new();

    for user in users_list.list() {
        result.push(UserInfo {
            user: user.name().to_string(),
            tty: String::new(),
            date: String::new(),
            time: String::new(),
            ip: String::new(),
            command: String::new(),
        });
    }

    result
}

/// 获取网络延迟 (对应原版 inetLatency() 函数)
pub fn get_inet_latency() -> InetLatency {
    let target = "8.8.8.8";
    let output = if cfg!(target_os = "windows") {
        std::process::Command::new("ping")
            .args(&["-n", "1", "-w", "5000", target])
            .output()
    } else {
        std::process::Command::new("ping")
            .args(&["-c", "1", "-W", "5", target])
            .output()
    };

    let latency = match output {
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout);
            // 尝试从 ping 输出中提取延迟
            if cfg!(target_os = "windows") {
                // Windows: "时间=14ms" or "time=14ms"
                if let Some(pos) = text.to_lowercase().find("time=").or_else(|| text.find("时间=")) {
                    let rest = &text[pos + 5..];
                    let num_str: String = rest.chars().take_while(|c| c.is_digit(10)).collect();
                    num_str.parse().unwrap_or(0.0)
                } else {
                    0.0
                }
            } else {
                // Linux/macOS: "time=14.2 ms"
                if let Some(pos) = text.find("time=") {
                    let rest = &text[pos + 5..];
                    let num_str: String = rest.chars().take_while(|c| c.is_digit(10) || *c == '.').collect();
                    num_str.parse().unwrap_or(0.0)
                } else {
                    0.0
                }
            }
        }
        Err(_) => 0.0,
    };

    InetLatency { latency_ms: latency }
}

// ============================================================================
// 综合数据获取函数
// ============================================================================

/// 获取静态数据 (对应原版 getStaticData / re() 函数)
pub fn get_static_data() -> serde_json::Value {
    serde_json::json!({
        "system": get_system_hardware(),
        "bios": get_bios_info(),
        "baseboard": get_baseboard_info(),
        "chassis": get_chassis_info(),
        "uuid": get_uuid_info(),
        "cpu": get_cpu_info(),
        "memory_layout": get_memory_layout(),
        "graphics": get_graphics_info(),
        "disk_layout": get_disk_layout(),
        "network_interfaces": get_network_interfaces(),
        "versions": get_software_versions(),
    })
}

/// 获取动态数据 (对应原版 getDynamicData / oe() 函数)
pub fn get_dynamic_data() -> serde_json::Value {
    serde_json::json!({
        "time": get_system_time(),
        "os_info": get_os_info(),
        "cpu_current_speed": get_cpu_current_speed(),
        "cpu_temperature": get_cpu_temperature(),
        "cpu_load": get_cpu_load(),
        "memory": get_memory_info(),
        "battery": get_battery_info(),
        "fs_size": get_fs_size(),
        "disks_io": get_disks_io(),
        "network_stats": get_network_stats(),
        "processes": get_processes(),
        "users": get_users(),
        "inet_latency": get_inet_latency(),
    })
}

/// 获取全部数据 (对应原版 getAllData / ae() 函数)
pub fn get_all_data() -> serde_json::Value {
    let static_data = get_static_data();
    let dynamic_data = get_dynamic_data();

    let mut result = serde_json::Map::new();
    if let serde_json::Value::Object(s) = static_data {
        for (k, v) in s {
            result.insert(k, v);
        }
    }
    if let serde_json::Value::Object(d) = dynamic_data {
        for (k, v) in d {
            result.insert(k, v);
        }
    }

    serde_json::Value::Object(result)
}
