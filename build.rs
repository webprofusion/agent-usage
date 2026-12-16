#[cfg(windows)]
#[path = "src/brand.rs"]
mod brand;

#[cfg(windows)]
fn main() {
    use image::{
        ExtendedColorType,
        codecs::ico::{IcoEncoder, IcoFrame},
    };
    println!("cargo:rerun-if-changed=src/brand.rs");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let frames = [16, 20, 24, 32, 40, 48, 64, 128, 256].map(|size| {
        IcoFrame::as_png(
            &brand::pixels(size, false),
            size,
            size,
            ExtendedColorType::Rgba8,
        )
        .unwrap()
    });
    let ico = out.join("agent-usage.ico");
    IcoEncoder::new(std::fs::File::create(&ico).unwrap())
        .encode_images(&frames)
        .unwrap();
    // GPUI's Windows backend loads the application icon from resource 1.
    let resource = out.join("agent-usage.rc");
    std::fs::write(
        &resource,
        format!(
            "1 ICON \"{}\"\n",
            ico.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    embed_resource::compile(resource, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}

#[cfg(not(windows))]
fn main() {}
