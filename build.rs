fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for name in ["OPENSSL_SRC_PERL", "PERL", "OPENSSL_RUST_USE_NASM"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    #[cfg(windows)]
    if std::env::var("TARGET").expect("TARGET").ends_with("-msvc") {
        windows_msvc::build().unwrap_or_else(|error| panic!("OpenSSL build failed: {error}"));
        return;
    }
    openssl_src::Build::new().build().print_cargo_metadata();
}

#[cfg(windows)]
mod windows_msvc {
    use std::{
        env,
        error::Error,
        fs, io,
        os::windows::fs::MetadataExt,
        path::{Path, PathBuf},
    };

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    pub(super) fn build() -> Result<(), Box<dyn Error>> {
        let work = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("openssl-build");
        // Start with an empty private directory, even after an interrupted installation.
        remove_work_tree(&work)?;
        match openssl_src::Build::new().out_dir(&work).try_build() {
            Ok(artifacts) => artifacts.print_cargo_metadata(),
            Err(error) => {
                // In openssl-src 400.0.2, nmake install_dev has already succeeded when
                // removing build/src fails on the generated read-only source files.
                let source = work.join("build").join("src");
                let denied = io::Error::from_raw_os_error(5);
                if openssl_src::version() != "400.0.2+4.0.3"
                    || error != format!("{}: {denied}", source.display())
                {
                    return Err(error.into());
                }
                let install = work.join("install");
                let lib = install.join("lib");
                let include = install.join("include");
                for artifact in [
                    lib.join("libssl.lib"),
                    lib.join("libcrypto.lib"),
                    include.join("openssl/ssl.h"),
                ] {
                    let metadata = fs::symlink_metadata(&artifact)?;
                    if !metadata.is_file()
                        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                        || metadata.len() == 0
                    {
                        return Err(format!(
                            "missing regular OpenSSL build artifact: {}",
                            artifact.display()
                        )
                        .into());
                    }
                }
                remove_work_tree(&source)?;
                // Match Artifacts::print_cargo_metadata for this Windows/MSVC installation.
                println!("cargo:rustc-link-search=native={}", lib.display());
                println!("cargo:rustc-link-lib=static=libssl");
                println!("cargo:rustc-link-lib=static=libcrypto");
                println!("cargo:include={}", include.display());
                println!("cargo:lib={}", lib.display());
                for system_lib in ["user32", "crypt32", "advapi32"] {
                    println!("cargo:rustc-link-lib={system_lib}");
                }
            }
        }
        Ok(())
    }

    fn remove_work_tree(path: &Path) -> io::Result<()> {
        match fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if error.kind() != io::ErrorKind::PermissionDenied => return Err(error),
            Err(_) => {}
        }
        clear_readonly_files(path)?;
        fs::remove_dir_all(path)
    }

    fn clear_readonly_files(path: &Path) -> io::Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other(format!(
                "refusing to traverse a reparse point: {}",
                path.display()
            )));
        }
        if metadata.is_dir() {
            for entry in fs::read_dir(path)? {
                clear_readonly_files(&entry?.path())?;
            }
        } else if metadata.is_file() && metadata.permissions().readonly() {
            let mut permissions = metadata.permissions();
            permissions.set_readonly(false);
            fs::set_permissions(path, permissions)?;
        }
        Ok(())
    }
}
