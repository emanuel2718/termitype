//! What there is to know about the computer, for the results that look like `neofetch`.
//!
//! All of it comes from the system itself or from small files. Other tools start a process for some
//! of it, like the version of the shell. That takes many times longer than a frame may.

use std::{env, sync::OnceLock, time::Duration};

/// What stays the same while the app runs. There is nothing if it is not known
#[derive(Debug, Default)]
pub struct Facts {
    pub user: String,
    pub host: String,
    pub os: Option<String>,
    pub kernel: Option<String>,
    pub shell: Option<String>,
    pub terminal: Option<String>,
    pub cpu: Option<String>,
    /// In bytes
    pub memory: Option<u64>,
}

/// It is only looked up when it is needed for the first time
pub fn facts() -> &'static Facts {
    static FACTS: OnceLock<Facts> = OnceLock::new();
    FACTS.get_or_init(|| Facts {
        user: first_var(&["USER", "USERNAME"]).unwrap_or_else(|| "user".to_string()),
        host: platform::host().unwrap_or_else(|| "localhost".to_string()),
        os: platform::os(),
        kernel: platform::kernel(),
        shell: first_var(&["SHELL"]).map(|path| file_name(&path).to_string()),
        terminal: terminal(),
        cpu: platform::cpu().map(|name| describe_cpu(&name)),
        memory: platform::memory(),
    })
}

/// How long the computer has been running
pub fn uptime() -> Option<Duration> {
    platform::uptime()
}

/// How many bytes of the memory are in use
pub fn used_memory() -> Option<u64> {
    platform::used_memory()
}

fn first_var(names: &[&str]) -> Option<String> {
    let vars = names.iter().filter_map(|name| env::var(name).ok());
    vars.map(|value| value.trim().to_string())
        .find(|value| !value.is_empty() && !value.contains(char::is_control))
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn terminal() -> Option<String> {
    let version = first_var(&["TERM_PROGRAM_VERSION"]).unwrap_or_default();
    match first_var(&["TERM_PROGRAM"]) {
        Some(name) => Some(describe_terminal(&name, &version)),
        None if env::var_os("WT_SESSION").is_some() => Some("Windows Terminal".to_string()),
        None => first_var(&["TERM"]).map(|name| name.trim_start_matches("xterm-").to_string()),
    }
}

fn describe_terminal(name: &str, version: &str) -> String {
    let name = match name {
        "Apple_Terminal" => "Apple Terminal",
        name => name.trim_end_matches(".app"),
    };
    // some are the number of a commit or of a build
    let is_short = version.contains('.') && version.len() <= 10;
    let version = if is_short { version } else { "" };
    format!("{name} {version}").trim_end().to_string()
}

/// Without what is on the sticker, and with the number of cores
fn describe_cpu(name: &str) -> String {
    let name = name.split(" @ ").next().unwrap_or(name);
    let name = name.replace("(R)", "").replace("(TM)", "");
    let words = name
        .split_whitespace()
        .filter(|word| !matches!(*word, "CPU" | "Processor") && !word.ends_with("-Core"));
    let mut name = words.collect::<Vec<_>>().join(" ");
    if let Ok(count) = std::thread::available_parallelism() {
        name.push_str(&format!(" ({count})"));
    }
    name
}

#[cfg(unix)]
mod unix {
    use std::{ffi::CStr, mem};

    fn text(chars: &[libc::c_char]) -> Option<String> {
        // SAFETY: the array lives as long as the pointer, and the caller made sure that it ends
        let text = unsafe { CStr::from_ptr(chars.as_ptr()) };
        let text = text.to_string_lossy().trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    pub fn host() -> Option<String> {
        let mut name = [0; 256];
        // SAFETY: it writes no more than the given length, which leaves the last zero alone
        let result = unsafe { libc::gethostname(name.as_mut_ptr(), name.len() - 1) };
        let name = text(&name).filter(|_| result == 0)?;
        // the rest is the name of the network
        name.split('.').next().map(str::to_string)
    }

    pub fn kernel() -> Option<String> {
        // SAFETY: arrays of numbers may be zero, and it only fills them with text that ends
        let (name, result) = unsafe {
            let mut name: libc::utsname = mem::zeroed();
            let result = libc::uname(&mut name);
            (name, result)
        };
        (result == 0).then_some(())?;
        Some(format!("{} {}", text(&name.sysname)?, text(&name.release)?))
    }
}

#[cfg(target_os = "macos")]
mod platform {
    pub use super::unix::{host, kernel};
    use std::{ffi::CStr, mem, ptr, time::Duration, time::SystemTime, time::UNIX_EPOCH};

    /// Returns how many bytes there are
    fn read<T>(name: &CStr, value: &mut T) -> Option<usize> {
        let mut size = mem::size_of::<T>();
        // SAFETY: it writes no more than `size` bytes. `T` is only ever made of numbers
        let result = unsafe {
            let value = ptr::from_mut(value).cast();
            libc::sysctlbyname(name.as_ptr(), value, &mut size, ptr::null_mut(), 0)
        };
        (result == 0).then_some(size)
    }

    fn read_text(name: &CStr) -> Option<String> {
        let mut text = [0_u8; 128];
        let size = read(name, &mut text)?;
        let text = CStr::from_bytes_until_nul(&text[..size]).ok()?;
        Some(text.to_string_lossy().into_owned())
    }

    pub fn os() -> Option<String> {
        read_text(c"kern.osproductversion").map(|version| format!("macOS {version}"))
    }

    pub fn cpu() -> Option<String> {
        read_text(c"machdep.cpu.brand_string")
    }

    pub fn memory() -> Option<u64> {
        let mut bytes = 0_u64;
        read(c"hw.memsize", &mut bytes).map(|_| bytes)
    }

    pub fn uptime() -> Option<Duration> {
        let mut start = libc::timeval {
            tv_sec: 0,
            tv_usec: 0,
        };
        read(c"kern.boottime", &mut start)?;
        let start = Duration::from_secs(start.tv_sec.try_into().ok()?);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        now.checked_sub(start)
    }

    /// The same as `fastfetch` counts: everything that could not be given to another app at once
    #[allow(deprecated)] // the replacement would be another crate for this one function
    pub fn used_memory() -> Option<u64> {
        // SAFETY: the struct is made of numbers, and `count` is how many of them there are
        let (pages, result, page_size) = unsafe {
            let mut pages: libc::vm_statistics64 = mem::zeroed();
            let mut count = libc::HOST_VM_INFO64_COUNT;
            let result = libc::host_statistics64(
                libc::mach_host_self(),
                libc::HOST_VM_INFO64,
                ptr::from_mut(&mut pages).cast(),
                &mut count,
            );
            (pages, result, libc::sysconf(libc::_SC_PAGESIZE))
        };
        (result == libc::KERN_SUCCESS).then_some(())?;
        let used = [
            pages.active_count,
            pages.inactive_count,
            pages.speculative_count,
            pages.wire_count,
            pages.compressor_page_count,
        ];
        let free = [pages.purgeable_count, pages.external_page_count];
        let sum = |counts: &[u32]| -> u64 { counts.iter().copied().map(u64::from).sum() };
        let count = sum(&used).checked_sub(sum(&free))?;
        Some(count * u64::try_from(page_size).ok()?)
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod platform {
    pub use super::unix::{host, kernel};
    use std::{fs, io::Read, time::Duration};

    pub fn os() -> Option<String> {
        // small containers do not have it
        let text = fs::read_to_string("/etc/os-release").unwrap_or_default();
        Some(super::os_release_name(&text))
    }

    pub fn cpu() -> Option<String> {
        // it says the same for every core, and there may be a lot of them
        let mut start = Vec::new();
        let file = fs::File::open("/proc/cpuinfo").ok()?;
        file.take(4096).read_to_end(&mut start).ok()?;
        let text = String::from_utf8_lossy(&start);
        let line = text.lines().find(|line| line.starts_with("model name"))?;
        Some(line.split_once(':')?.1.trim().to_string())
    }

    pub fn memory() -> Option<u64> {
        super::meminfo(&fs::read_to_string("/proc/meminfo").ok()?, "MemTotal:")
    }

    pub fn used_memory() -> Option<u64> {
        let text = fs::read_to_string("/proc/meminfo").ok()?;
        let available = super::meminfo(&text, "MemAvailable:")?;
        super::meminfo(&text, "MemTotal:")?.checked_sub(available)
    }

    pub fn uptime() -> Option<Duration> {
        let text = fs::read_to_string("/proc/uptime").ok()?;
        let seconds = text.split('.').next()?.parse().ok()?;
        Some(Duration::from_secs(seconds))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
mod platform {
    use std::time::Duration;

    #[cfg(unix)]
    pub use super::unix::{host, kernel};

    #[cfg(not(unix))]
    pub fn host() -> Option<String> {
        super::first_var(&["COMPUTERNAME"])
    }

    #[cfg(not(unix))]
    pub fn kernel() -> Option<String> {
        None
    }

    pub fn os() -> Option<String> {
        Some(
            if cfg!(windows) {
                "Windows"
            } else {
                std::env::consts::OS
            }
            .to_string(),
        )
    }

    pub fn cpu() -> Option<String> {
        super::first_var(&["PROCESSOR_IDENTIFIER"])
    }

    pub fn memory() -> Option<u64> {
        None
    }

    pub fn used_memory() -> Option<u64> {
        None
    }

    pub fn uptime() -> Option<Duration> {
        None
    }
}

#[cfg_attr(not(any(target_os = "linux", target_os = "android")), allow(dead_code))]
fn os_release_name(text: &str) -> String {
    let value = |key| text.lines().find_map(|line| line.strip_prefix(key));
    let name = value("PRETTY_NAME=").or_else(|| value("NAME="));
    let name = name.unwrap_or_default().trim().trim_matches(['"', '\'']);
    let is_android = cfg!(target_os = "android");
    match name {
        "" if is_android => "Android".to_string(),
        "" => "Linux".to_string(),
        name => name.to_string(),
    }
}

/// The file has kibibytes
#[cfg_attr(not(any(target_os = "linux", target_os = "android")), allow(dead_code))]
fn meminfo(text: &str, key: &str) -> Option<u64> {
    let value = text.lines().find_map(|line| line.strip_prefix(key))?;
    let kibibytes: u64 = value.split_whitespace().next()?.parse().ok()?;
    kibibytes.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_there_is_something_to_tell() {
        let facts = facts();
        for text in [&facts.user, &facts.host] {
            assert!(!text.is_empty() && !text.contains(char::is_control));
        }
        assert!(!facts.host.contains('.'), "{}", facts.host);
        assert!(facts.os.is_some());
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            assert!(facts.kernel.is_some());
            assert!(uptime().unwrap() > Duration::ZERO);
            let used = used_memory().unwrap();
            assert!(used > 0 && used < facts.memory.unwrap());
        }
    }

    #[test]
    fn test_describe_cpu() {
        let describe = |name| {
            let name = describe_cpu(name);
            name.rsplit_once(" (")
                .map_or(name.clone(), |it| it.0.to_string())
        };
        assert_eq!(describe("Apple M4"), "Apple M4");
        assert_eq!(
            describe("Intel(R) Core(TM) i7-9750H CPU @ 2.60GHz"),
            "Intel Core i7-9750H"
        );
        assert_eq!(
            describe("AMD Ryzen 9 5950X 16-Core Processor"),
            "AMD Ryzen 9 5950X"
        );
    }

    #[test]
    fn test_describe_terminal() {
        assert_eq!(describe_terminal("ghostty", "1.2.3"), "ghostty 1.2.3");
        assert_eq!(describe_terminal("iTerm.app", "3.5.0"), "iTerm 3.5.0");
        assert_eq!(describe_terminal("Apple_Terminal", "455"), "Apple Terminal");
        let commit = "20240203-110809-5046fc22";
        assert_eq!(describe_terminal("WezTerm", commit), "WezTerm");
    }

    #[test]
    fn test_linux_files() {
        let release = "NAME=Fedora\nPRETTY_NAME=\"Fedora Linux 43\"\nID=fedora";
        assert_eq!(os_release_name(release), "Fedora Linux 43");
        assert_eq!(os_release_name("NAME='Void'"), "Void");
        for unnamed in ["", "ID=arch", "NAME=\"\""] {
            assert_eq!(os_release_name(unnamed), "Linux");
        }
        let memory = "MemTotal:       16384 kB\nMemAvailable:    4096 kB\n";
        assert_eq!(meminfo(memory, "MemTotal:"), Some(16 << 20));
        assert_eq!(meminfo(memory, "SwapTotal:"), None);
    }
}
