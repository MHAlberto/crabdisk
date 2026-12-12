fn main() {
    #[cfg(target_os = "windows")]
    windows_resources::embed();
}

#[cfg(target_os = "windows")]
mod windows_resources {
    use std::env;
    use std::fs;
    use std::path::Path;

    pub fn embed() {
        let manifest_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
        let png_path = Path::new(&manifest_dir).join("../../assets/crabspace-logo.png");
        println!("cargo:rerun-if-changed={}", png_path.display());
        println!("cargo:rerun-if-changed=build.rs");

        let png_bytes = fs::read(&png_path).expect("Cannot read assets/crabspace-logo.png");
        let out_dir = env::var_os("OUT_DIR").expect("OUT_DIR");
        let out_dir = Path::new(&out_dir);

        // Build a valid Windows ICO container wrapping the 256x256 transparent PNG directly.
        let ico_path = out_dir.join("crabspace.ico");
        let ico_bytes = wrap_png_as_ico(&png_bytes);
        fs::write(&ico_path, ico_bytes).expect("Cannot write crabspace.ico");

        let ico_escaped = ico_path.to_string_lossy().replace('\\', "/");
        let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());
        let major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".to_string());
        let minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "1".to_string());
        let patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".to_string());

        let rc_path = out_dir.join("crabspace.rc");
        let rc_content = format!(
            r#"1 ICON "{ico_escaped}"
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0
FILEOS 0x40004L
FILETYPE 1
FILESUBTYPE 0
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "CrabSpace Contributors\0"
            VALUE "FileDescription", "CrabSpace - Native Storage Intelligence\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "InternalName", "crabspace\0"
            VALUE "OriginalFilename", "crabspace.exe\0"
            VALUE "ProductName", "CrabSpace\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
        );
        fs::write(&rc_path, rc_content).expect("Cannot write crabspace.rc");
        embed_resource::compile_for(&rc_path, ["crabspace"], embed_resource::NONE)
            .manifest_required()
            .expect("Failed to compile Windows resources for crabspace.exe");
    }

    fn wrap_png_as_ico(png: &[u8]) -> Vec<u8> {
        // ICONDIR (6 bytes) + 1 ICONDIRENTRY (16 bytes) + PNG payload
        let mut ico = Vec::with_capacity(22 + png.len());
        ico.extend_from_slice(&0u16.to_le_bytes()); // Reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // Type = 1 (ICON)
        ico.extend_from_slice(&1u16.to_le_bytes()); // Count = 1
        ico.push(0); // Width = 0 means 256px
        ico.push(0); // Height = 0 means 256px
        ico.push(0); // Color count
        ico.push(0); // Reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // Planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // BitCount (32-bit RGBA)
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes()); // BytesInRes
        ico.extend_from_slice(&22u32.to_le_bytes()); // ImageOffset
        ico.extend_from_slice(png);
        ico
    }
}
