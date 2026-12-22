use std::{env, fs, path::PathBuf};

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_MANIFEST: u16 = 24;

fn main() {
    for path in ["build.rs", "app.manifest", "assets/icon.ico"] {
        println!("cargo:rerun-if-changed={path}");
    }

    let icon = fs::read("assets/icon.ico")
        .unwrap_or_else(|error| panic!("Cannot read assets/icon.ico: {error}"));
    let manifest = fs::read("app.manifest")
        .unwrap_or_else(|error| panic!("Cannot read app.manifest: {error}"));

    let mut resources = Vec::new();
    append_resource(&mut resources, 0, 0, 0, 0, &[]);
    append_icons(&mut resources, &icon);
    append_resource(&mut resources, RT_MANIFEST, 1, 0x0030, 0x0409, &manifest);

    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo did not set OUT_DIR"))
        .join("app.res");
    fs::write(&output, resources)
        .unwrap_or_else(|error| panic!("Cannot write {}: {error}", output.display()));
    println!("cargo:rustc-link-arg-bins={}", output.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
}

fn append_resource(
    output: &mut Vec<u8>,
    resource_type: u16,
    name: u16,
    flags: u16,
    language: u16,
    data: &[u8],
) {
    let size = u32::try_from(data.len()).expect("Resource data exceeds the Win32 size limit");
    output.extend_from_slice(&size.to_le_bytes());
    output.extend_from_slice(&32u32.to_le_bytes());
    for field in [0xffff, resource_type, 0xffff, name] {
        output.extend_from_slice(&field.to_le_bytes());
    }
    output.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    output.extend_from_slice(&flags.to_le_bytes());
    output.extend_from_slice(&language.to_le_bytes());
    output.extend_from_slice(&[0; 8]); // Version and Characteristics
    output.extend_from_slice(data);
    output.resize(output.len().next_multiple_of(4), 0);
}

fn append_icons(output: &mut Vec<u8>, icon: &[u8]) {
    const DIRECTORY_SIZE: usize = 6;
    const ENTRY_SIZE: usize = 16;

    let header = icon.get(..DIRECTORY_SIZE).expect("assets/icon.ico has a truncated header");
    assert_eq!(&header[..4], &[0, 0, 1, 0], "assets/icon.ico has an invalid icon header");
    let count = u16::from_le_bytes([header[4], header[5]]);
    assert!(count > 0, "assets/icon.ico contains no images");
    let directory_end = DIRECTORY_SIZE + usize::from(count) * ENTRY_SIZE;
    let directory = icon
        .get(DIRECTORY_SIZE..directory_end)
        .expect("assets/icon.ico has a truncated image directory");
    let mut group = Vec::with_capacity(DIRECTORY_SIZE + usize::from(count) * 14);
    group.extend_from_slice(header);
    for (id, entry) in (1..=count).zip(directory.chunks_exact(ENTRY_SIZE)) {
        let size = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        let image = offset
            .checked_add(size)
            .filter(|_| size > 0 && offset >= directory_end)
            .and_then(|end| icon.get(offset..end))
            .unwrap_or_else(|| panic!("assets/icon.ico image {id} has an invalid offset or size"));
        append_resource(output, RT_ICON, id, 0x1010, 0x0409, image);
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    append_resource(output, RT_GROUP_ICON, 1, 0x1030, 0x0409, &group);
}
