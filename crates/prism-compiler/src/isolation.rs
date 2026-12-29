use anyhow::Result;
use prism_compiler_protocol::CompileRequest;

#[cfg(target_os = "macos")]
pub fn restrict(r: &CompileRequest) -> Result<()> {
    use std::ffi::{CStr, CString, c_char};
    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, err: *mut *mut c_char) -> i32;
        fn sandbox_free_error(err: *mut c_char);
    }
    let mut policy = String::from(
        "(version 1)(allow default)(deny process-exec)(deny process-fork)(deny file-write*)(deny file-read-data)(allow file-read-data (subpath \"/usr/lib\") (subpath \"/System\") (subpath \"/Library/Fonts\") (subpath \"/private/etc\") (subpath \"/dev\"))",
    );
    if !r.downloads {
        policy.push_str("(deny network-outbound)");
    }
    for (path, perm) in [
        (&r.root, "file-read* file-read-data"),
        (
            &r.output,
            "file-read* file-read-data file-write* file-write-create file-write-data",
        ),
        (
            &r.cache,
            "file-read* file-read-data file-write* file-write-create file-write-data",
        ),
    ] {
        let path = path.canonicalize()?;
        let lit = serde_json::to_string(&path)?;
        policy.push_str(&format!("(allow {perm} (subpath {lit}))"));
    }
    let policy = CString::new(policy)?;
    let mut err = std::ptr::null_mut();
    // SAFETY: sandbox_init consumes a live C string synchronously. A returned
    // diagnostic belongs to Seatbelt and is released with its matching API.
    unsafe {
        if sandbox_init(policy.as_ptr(), 0, &mut err) != 0 {
            anyhow::ensure!(!err.is_null(), "Cannot isolate compiler");
            let message = CStr::from_ptr(err).to_string_lossy().into_owned();
            sandbox_free_error(err);
            anyhow::bail!("Cannot isolate compiler: {message}");
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn restrict(r: &CompileRequest) -> Result<()> {
    use landlock::{
        ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, NetPort, Ruleset, RulesetAttr,
        RulesetCreatedAttr, RulesetStatus, path_beneath_rules,
    };
    // Execution is never granted, even inside the project and cache. Require
    // Landlock file protection and use TCP controls on kernels with ABI 4+.
    let read = AccessFs::ReadFile | AccessFs::ReadDir;
    let write = AccessFs::from_all(ABI::V5) & !AccessFs::Execute;
    let mut ruleset = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(ABI::V1))?
        .set_compatibility(CompatLevel::BestEffort)
        .handle_access(AccessFs::from_all(ABI::V5))?
        .handle_access(AccessNet::ConnectTcp | AccessNet::BindTcp)?
        .create()?
        .add_rules(path_beneath_rules([&r.root], read))?
        .add_rules(path_beneath_rules([&r.output, &r.cache], write))?
        .add_rules(path_beneath_rules(
            [
                "/usr/share/fonts",
                "/usr/share/fontconfig",
                "/usr/share/icu",
                "/usr/share/ca-certificates",
                "/usr/lib",
                "/lib",
                "/lib64",
                "/var/cache/fontconfig",
                "/etc/fonts",
                "/etc/ssl",
                "/etc/hosts",
                "/etc/resolv.conf",
                "/etc/nsswitch.conf",
                "/etc/localtime",
                "/dev/urandom",
                "/dev/random",
            ],
            read,
        ))?
        .add_rules(path_beneath_rules(["/dev/null", "/dev/zero"], write))?;
    if r.downloads {
        ruleset = ruleset.add_rule(NetPort::new(443, AccessNet::ConnectTcp))?;
    }
    anyhow::ensure!(
        ruleset.restrict_self()?.ruleset != RulesetStatus::NotEnforced,
        "Prism compiler needs Landlock filesystem support"
    );
    Ok(())
}

#[cfg(windows)]
pub fn restrict(_: &CompileRequest) -> Result<()> {
    use windows_sys::Win32::System::Threading::{
        ProcessChildProcessPolicy, SetProcessMitigationPolicy,
    };
    // PROCESS_MITIGATION_CHILD_PROCESS_POLICY.NoChildProcessCreation. This
    // also covers engine fallbacks that use an absolute executable path.
    let flags: u32 = 1;
    // SAFETY: the policy buffer is one DWORD and valid for the duration of
    // SetProcessMitigationPolicy, which applies only to this worker.
    let result = unsafe {
        SetProcessMitigationPolicy(
            ProcessChildProcessPolicy,
            (&raw const flags).cast(),
            std::mem::size_of_val(&flags),
        )
    };
    if result == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
