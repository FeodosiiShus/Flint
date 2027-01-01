//! Without `hyperfine` on the machine the profiler must stop before
//! profiling, say why, and exit non-zero — instead of listing every test
//! as failed while profiling.

#[cfg(unix)]
#[test]
fn test_perf_stops_when_hyperfine_missing() {
    use std::os::unix::fs::PermissionsExt;

    let root = std::env::temp_dir().join(format!(
        "perf-test-missing-hyperfine-{}",
        std::process::id()
    ));
    match std::fs::remove_dir_all(&root) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => panic!("could not remove {}: {err}", root.display()),
    }
    let empty_put = root.join("put");
    let empty_home = root.join("home");
    std::fs::create_dir_all(&empty_put).unwrap();
    std::fs::create_dir_all(&empty_home).unwrap();

    // A fake test binary listing one perf test (with its metadata twin) and
    // answering metadata runs, so the profiler reaches the profiling step.
    let fake_test_bin = root.join("gpui-0000000000000000");
    std::fs::write(
        &fake_test_bin,
        "#!/bin/sh\n\
         case \" $* \" in\n\
         *\" --list \"*) printf '%s\\n' 'bench__ZED_PERF_FN: test' 'bench__ZED_PERF_MDATA: test' ;;\n\
         *__ZED_PERF_MDATA*) printf '%s\\n' \
         'ZED_MDATA_version 0' 'ZED_MDATA_iter_count 3' 'ZED_MDATA_importance average' 'ZED_MDATA_weight 50' ;;\n\
         *) exit 0 ;;\n\
         esac\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake_test_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

    let out = smol::block_on(
        smol::process::Command::new(env!("CARGO_BIN_EXE_perf"))
            .arg(&fake_test_bin)
            .env("PATH", &empty_put)
            .env("HOME", &empty_home)
            .output(),
    )
    .unwrap();

    assert_eq!(
        out.status.code(),
        Some(1),
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Couldn't find the Hyperfine binary on the system"),
        "stderr: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.contains("errored while profiling"),
        "stdout: {stdout}"
    );
}
