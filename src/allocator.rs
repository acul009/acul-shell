//! Keep large wallpaper buffers out of glibc's long-lived worker heaps.
use std::env;
use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::process::Command;

const THRESHOLD: &str = "MALLOC_MMAP_THRESHOLD_";
const MARKER: &str = "ACUL_SHELL_MMAP_DEFAULT";

fn has_threshold(tunables: &OsStr) -> bool {
    tunables
        .as_encoded_bytes()
        .split(|&byte| byte == b':')
        .any(|setting| setting.starts_with(b"glibc.malloc.mmap_threshold="))
}

/// glibc reads its allocator settings before main. Replace this process once,
/// before binding the control socket, unless the caller supplied a threshold.
pub fn configure() {
    if env::var_os(MARKER).is_some()
        || env::var_os(THRESHOLD).is_some()
        || env::var_os("GLIBC_TUNABLES").is_some_and(|value| has_threshold(&value))
    {
        return;
    }

    let mut args = env::args_os();
    let mut command = Command::new("/proc/self/exe");
    if let Some(name) = args.next() {
        command.arg0(name);
    }
    let error = command
        .args(args)
        .env(THRESHOLD, "131072")
        .env(MARKER, "1")
        .exec();
    eprintln!("Using the system allocator defaults: {error}");
}

/// Applications launched by the shell should inherit only the user's settings.
pub fn prepare_child(command: &mut Command) {
    if env::var_os(MARKER).is_some() {
        command.env_remove(MARKER).env_remove(THRESHOLD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_the_glibc_mmap_threshold_key() {
        assert!(has_threshold(OsStr::new(
            "glibc.malloc.arena_max=2:glibc.malloc.mmap_threshold=65536:other=1"
        )));
        assert!(!has_threshold(OsStr::new(
            "glibc.malloc.trim_threshold=0:other=glibc.malloc.mmap_threshold=1"
        )));
    }
}
