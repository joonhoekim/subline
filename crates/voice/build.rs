use std::{env, fs, path::PathBuf};

fn version(header: &PathBuf, major: &str, minor: &str) -> (String, String) {
    let text = fs::read_to_string(header).unwrap();
    let get = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix("#define ")?.strip_prefix(name)?.split_whitespace().next().map(str::to_owned))
            .unwrap_or_else(|| panic!("{name} not found in {}", header.display()))
    };
    (get(major), get(minor))
}

fn main() {
    println!("cargo:rerun-if-env-changed=QNN_SDK_ROOT");
    println!("cargo:rustc-check-cfg=cfg(qnn)");
    let Ok(root) = env::var("QNN_SDK_ROOT") else {
        println!("cargo:warning=QNN_SDK_ROOT is not set: subline-voice is built without the HTP backend");
        return;
    };
    let inc = PathBuf::from(root).join("include/QNN");
    let bindings = bindgen::Builder::default()
        .header_contents("qnn.h", "#include <stdbool.h>\n#include \"QnnInterface.h\"\n#include \"System/QnnSystemInterface.h\"\n#include \"HTP/QnnHtpDevice.h\"\n")
        .clang_arg(format!("-I{}", inc.display()))
        .allowlist_type("Qnn.*")
        .allowlist_var("QNN_.*")
        .derive_default(true)
        .generate()
        .expect("bindgen over the QNN headers");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    bindings.write_to_file(out.join("qnn.rs")).unwrap();

    let (ma, mi) = version(&inc.join("QnnCommon.h"), "QNN_API_VERSION_MAJOR", "QNN_API_VERSION_MINOR");
    let (sma, smi) = version(&inc.join("System/QnnSystemCommon.h"), "QNN_SYSTEM_API_VERSION_MAJOR", "QNN_SYSTEM_API_VERSION_MINOR");
    fs::write(
        out.join("qnn_ver.rs"),
        format!(
            "pub type Core = QnnInterface_ImplementationV{ma}_{mi}_t;\n\
             pub type System = QnnSystemInterface_ImplementationV{sma}_{smi}_t;\n\
             pub unsafe fn core(i: &QnnInterface_t) -> &Core {{ unsafe {{ &i.__bindgen_anon_1.v{ma}_{mi} }} }}\n\
             pub unsafe fn system(i: &QnnSystemInterface_t) -> &System {{ unsafe {{ &i.__bindgen_anon_1.v{sma}_{smi} }} }}\n"
        ),
    )
    .unwrap();
    println!("cargo:rustc-cfg=qnn");
}
