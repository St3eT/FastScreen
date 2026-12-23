//! Arguments the program is started with.

/// Starts without a window or questions, used when signing in.
pub const BACKGROUND: &str = "--background";
/// Runs the program from where it is.
pub const PORTABLE: &str = "--portable";
/// Given to the installed program when it starts for the first time.
pub const INSTALLED: &str = "--installed";
pub const UNINSTALL: &str = "--uninstall";
/// Followed by the process id of the program that was replaced by a newer one.
pub const UPDATED: &str = "--updated";

pub fn has(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

pub fn value(name: &str) -> Option<String> {
    std::env::args().skip_while(|a| a != name).nth(1)
}
