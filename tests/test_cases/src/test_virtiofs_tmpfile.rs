use macros::{guest, host};

pub struct TestVirtiofsTmpfile;

const LINKED_NAME: &str = "tmpfile_linked";
const CONTENT: &[u8] = b"written through O_TMPFILE";

#[host]
mod host {
    use super::*;

    use crate::common::setup_fs_and_enter;
    use crate::{krun_call, krun_call_u32};
    use crate::{Test, TestOutcome, TestSetup};
    use krun_sys::*;
    use std::fs;

    impl Test for TestVirtiofsTmpfile {
        fn start_vm(self: Box<Self>, test_setup: TestSetup) -> anyhow::Result<()> {
            unsafe {
                krun_call!(krun_set_log_level(KRUN_LOG_LEVEL_TRACE))?;
                let ctx = krun_call_u32!(krun_create_ctx())?;
                krun_call!(krun_set_vm_config(ctx, 1, 512))?;
                setup_fs_and_enter(ctx, test_setup)?;
            }
            Ok(())
        }

        fn check(self: Box<Self>, stdout: Vec<u8>, test_setup: TestSetup) -> TestOutcome {
            let output = String::from_utf8(stdout).unwrap();
            if output != "OK\n" {
                return TestOutcome::Fail(format!(
                    "expected exactly {:?}, got {:?}",
                    "OK\n", output
                ));
            }

            let path = test_setup.tmp_dir.join("rootfs").join(LINKED_NAME);
            match fs::read(&path) {
                Ok(data) if data == CONTENT => TestOutcome::Pass,
                Ok(data) => {
                    TestOutcome::Fail(format!("host: {} contains {data:?}", path.display()))
                }
                Err(e) => TestOutcome::Fail(format!("host: read {}: {e}", path.display())),
            }
        }
    }
}

#[guest]
mod guest {
    use super::*;
    use crate::Test;

    use nix::libc;
    use std::ffi::CString;
    use std::fs::{self, OpenOptions};
    use std::io::{self, Write};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::os::unix::io::AsRawFd;

    impl Test for TestVirtiofsTmpfile {
        fn in_guest(self: Box<Self>) {
            let mut file = OpenOptions::new()
                .write(true)
                .mode(0o600)
                .custom_flags(libc::O_TMPFILE)
                .open("/")
                .expect("open(O_TMPFILE) on the virtio-fs root");
            file.write_all(CONTENT).unwrap();

            let meta = file.metadata().unwrap();
            assert_eq!(
                meta.nlink(),
                0,
                "an O_TMPFILE file must not have a name yet"
            );
            assert_eq!(meta.mode() & 0o777, 0o600);

            let fd_path = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd())).unwrap();
            let target = CString::new(format!("/{LINKED_NAME}")).unwrap();
            let ret = unsafe {
                libc::linkat(
                    libc::AT_FDCWD,
                    fd_path.as_ptr(),
                    libc::AT_FDCWD,
                    target.as_ptr(),
                    libc::AT_SYMLINK_FOLLOW,
                )
            };
            assert_eq!(ret, 0, "linkat: {}", io::Error::last_os_error());
            drop(file);

            assert_eq!(fs::read(format!("/{LINKED_NAME}")).unwrap(), CONTENT);
            println!("OK");
        }
    }
}
