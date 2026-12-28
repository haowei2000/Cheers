use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let descriptor_path = args.next().ok_or("descriptor path required")?;
    let descriptor = fs::read(&descriptor_path)?;
    let out = PathBuf::from(args.next().ok_or("output path required")?);
    fs::create_dir_all(&out)?;
    let mut prost = prost_build::Config::new();
    prost
        .out_dir(&out)
        .enable_type_names()
        .btree_map(["."])
        .skip_protoc_run()
        .file_descriptor_set_path(descriptor_path);
    prost.compile_protos(&[] as &[&str], &[] as &[&str])?;
    fs::write(out.join("contracts.binpb"), descriptor)?;
    Ok(())
}
