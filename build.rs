fn shell_icon() {
    use std::{env, fs, path::PathBuf, process::Command};
    println!("cargo:rerun-if-changed=src/BitWave.ico");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let res = out.join("BitWave.res");
    let rc = out.join("BitWave.rc");
    let version = env!("CARGO_PKG_VERSION");
    let resource = r#"
101 ICON "src/BitWave.ico"
1 VERSIONINFO
FILEVERSION @NUM@
PRODUCTVERSION @NUM@
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "BitWave\0"
            VALUE "FileDescription", "BitWave\0"
            VALUE "FileVersion", "@VER@\0"
            VALUE "InternalName", "BitWave\0"
            VALUE "OriginalFilename", "BitWave.exe\0"
            VALUE "ProductName", "BitWave\0"
            VALUE "ProductVersion", "@VER@\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#;
    let numbers = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    fs::write(
        &rc,
        resource
            .replace("@NUM@", &numbers)
            .replace("@VER@", version),
    )
    .unwrap();
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap_or_default())
        .join("Windows Kits/10/bin");
    let compiler = fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|dir| dir.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| PathBuf::from("rc.exe"));
    let ok = Command::new(compiler)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(rc)
        .status();
    assert!(
        ok.is_ok_and(|s| s.success()),
        "Windows SDK resource compiler (rc.exe) is required"
    );
    println!("cargo:rustc-link-arg-bins={}", res.display());
}
fn main() {
    shell_icon();
    println!("cargo:rerun-if-changed=src/desktop.cpp");
    println!("cargo:rerun-if-changed=src/vault_tpm.cpp");
    println!("cargo:rerun-if-changed=src/vault_hello.cpp");
    println!("cargo:rerun-if-changed=src/endpoint_clipboard.h");
    cc::Build::new()
        .cpp(true)
        .flag("/std:c++20")
        .flag("/utf-8")
        .flag("/EHsc")
        .file("src/desktop.cpp")
        .file("src/vault_tpm.cpp")
        .file("src/vault_hello.cpp")
        .compile("bitwave_desktop");
    for lib in [
        "dwrite",
        "d2d1",
        "windowscodecs",
        "ole32",
        "user32",
        "comdlg32",
        "gdi32",
        "shell32",
        "comctl32",
        "winmm",
        "advapi32",
        "wtsapi32",
        "windowsapp",
        "ncrypt",
        "tbs",
    ] {
        println!("cargo:rustc-link-lib={lib}");
    }
    let dir = "vendor/speexdsp";
    println!("cargo:rerun-if-changed={dir}");
    let mut native = cc::Build::new();
    native
        .include(dir)
        .include(format!("{dir}/include"))
        .define("HAVE_CONFIG_H", None)
        .define("_CRT_SECURE_NO_WARNINGS", None)
        .warnings(false);
    for unit in [
        "mdf",
        "preprocess",
        "fftwrap",
        "filterbank",
        "smallft",
        "resample",
    ] {
        native.file(format!("{dir}/libspeexdsp/{unit}.c"));
    }
    native.compile("oz_speexdsp");
}
