use anyhow::Result;
use std::io::{Cursor, Read, Write};
use tectonic::status::NoopStatusBackend;
use tectonic_bundles::{Bundle, zip::ZipBundle};
use tectonic_io_base::IoProvider;
use zip::{ZipWriter, write::SimpleFileOptions};

#[test]
fn tectonic_lists_and_reads_deflated_bundle_entries() -> Result<()> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let name = "tex/bài.tex";
    writer.start_file(name, options)?;
    writer.write_all(b"Hello, TeX!")?;
    writer.start_file("SHA256SUM", options)?;
    let digest = "ab".repeat(32);
    writer.write_all(digest.as_bytes())?;

    let mut bundle = ZipBundle::new(writer.finish()?)?;
    assert_eq!(bundle.all_files(), [name, "SHA256SUM"]);
    assert_eq!(bundle.get_digest()?.to_string(), digest);
    let mut contents = String::new();
    bundle
        .input_open_name(name, &mut NoopStatusBackend {})
        .must_exist()?
        .read_to_string(&mut contents)?;
    assert_eq!(contents, "Hello, TeX!");
    Ok(())
}
