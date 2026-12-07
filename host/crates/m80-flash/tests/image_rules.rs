//! README "Image acceptance rules" I1–I8: every case of `fixtures/image_cases.json` (the reference model, which
//! `tools/hw/hw_store.accept` also passes, `tests/tools_hw/test_store.py`), through the file reader as the service
//! reads them (I1's recipes on real temporary files), plus the strict readings where the model is silent.
mod common;

use common::*;
use m80_flash::image::{
    build_id, check_image, check_image_file, manifest_path, parse_app_image, read_back_manifest,
    read_image_file, read_manifest_file, split_build, version_key, Manifest, MANIFEST_REQUIRED,
};
use m80_flash::{fake, APP_MAX};
use std::path::Path;

/// Writes a case's image and manifest as `m80fw.bin` / `m80fw.bin.json` in `dir` (the recipe `missing` writes none).
fn materialize(dir: &Path, c: &serde_json::Value) -> std::path::PathBuf {
    let img = dir.join("m80fw.bin");
    if let Some(b64) = c["image_b64"].as_str() {
        std::fs::write(&img, unbase64(b64)).unwrap();
    } else if let Some(n) = c["recipe"]["zeros"].as_u64() {
        std::fs::write(&img, vec![0u8; n as usize]).unwrap();
    }
    let man = manifest_path(&img);
    if let Some(text) = c["manifest_text"].as_str() {
        std::fs::write(&man, text).unwrap();
    } else if !c["manifest"].is_null() {
        std::fs::write(&man, serde_json::to_string(&c["manifest"]).unwrap()).unwrap();
    }
    img
}

#[test]
fn every_image_case_of_the_contract() {
    let doc = fixture("image_cases.json");
    let proto = doc["constants"]["proto"].as_u64().unwrap() as u32;
    let cases = doc["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 43, "the fixture's cases");
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = materialize(dir.path(), c);
        let want: Vec<&str> = c["expected"]["refusals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_str().unwrap())
            .collect();
        match check_image_file(&path, proto) {
            Ok(img) => {
                assert!(
                    want.is_empty(),
                    "{name}: accepted, the contract refuses {want:?}"
                );
                let acc = &c["expected"]["accepted"];
                assert_eq!(
                    hex(&img.sha256()),
                    acc["sha256"].as_str().unwrap(),
                    "{name}"
                );
                assert_eq!(img.manifest().build(), acc["build"].as_str(), "{name}");
                assert_eq!(
                    img.bytes().len() as u64,
                    acc["size"].as_u64().unwrap(),
                    "{name}"
                );
                let desc = img.image().desc.as_ref().unwrap();
                assert_eq!(desc.version, acc["version"].as_str().unwrap(), "{name}");
                assert_eq!(
                    (
                        u64::from(img.image().min_rev),
                        u64::from(img.image().max_rev)
                    ),
                    (
                        acc["rev_min"].as_u64().unwrap(),
                        acc["rev_max"].as_u64().unwrap()
                    ),
                    "{name}"
                );
                assert_eq!(hex(&img.md5()), {
                    use md5::Digest;
                    hex(&md5::Md5::digest(img.bytes()))
                });
            }
            Err(r) => {
                assert_eq!(kinds(&r), want, "{name}: {r:?}");
                if let Some(fields) = c["expected"]["manifest_fields"].as_array() {
                    let fields: Vec<&str> = fields.iter().map(|f| f.as_str().unwrap()).collect();
                    let mm = r.iter().find(|r| r.kind == "manifest_mismatch").unwrap();
                    assert_eq!(
                        mm.detail,
                        format!("differs: {}", fields.join(", ")),
                        "{name}"
                    );
                }
                // the details are informative, but ours are the model's words where both say the same thing
                for (got, want) in r.iter().zip(c["expected"]["details"].as_array().unwrap()) {
                    let want = want.as_str().unwrap();
                    if !matches!(got.kind, "manifest_missing" | "image_unreadable") {
                        assert_eq!(got.detail, want, "{name}");
                    }
                }
            }
        }
    }
}

#[test]
fn i1_refuses_a_large_file_before_reading_it_and_never_reads_more() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("big.bin");
    let f = std::fs::File::create(&p).unwrap();
    f.set_len(u64::from(APP_MAX) * 3).unwrap(); // sparse: reading it all would be the bug
    let r = read_image_file(&p).unwrap_err();
    assert_eq!(r.kind, "image_too_large");
    assert_eq!(
        r.detail,
        format!("{} bytes; at most {APP_MAX}", u64::from(APP_MAX) * 3)
    );
    // a directory and a missing path are unreadable
    assert_eq!(
        read_image_file(dir.path()).unwrap_err().kind,
        "image_unreadable"
    );
    let r = read_image_file(&dir.path().join("nope.bin")).unwrap_err();
    assert_eq!(
        (r.kind, r.detail.as_str()),
        ("image_unreadable", "No such file or directory (os error 2)")
    );
    // exactly the slot's size is read
    let ok = dir.path().join("slot.bin");
    std::fs::write(&ok, vec![0u8; APP_MAX as usize]).unwrap();
    assert_eq!(read_image_file(&ok).unwrap().len(), APP_MAX as usize);
}

#[test]
fn the_manifest_file_is_read_as_the_store_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let img = dir.path().join("m80fw.bin");
    assert_eq!(manifest_path(&img), dir.path().join("m80fw.bin.json"));
    assert_eq!(
        read_manifest_file(&manifest_path(&img)),
        None,
        "absent: manifest_missing"
    );
    std::fs::write(manifest_path(&img), "{\"v\": 1,").unwrap();
    assert_eq!(
        read_manifest_file(&manifest_path(&img)),
        Some(Manifest(serde_json::Value::Null))
    );
    std::fs::write(manifest_path(&img), vec![b' '; 64 * 1024 + 1]).unwrap();
    assert_eq!(
        read_manifest_file(&manifest_path(&img)),
        Some(Manifest(serde_json::Value::Null)),
        "larger than 64 KiB: not read"
    );
    std::fs::create_dir(dir.path().join("d.json")).unwrap();
    assert_eq!(
        read_manifest_file(&dir.path().join("d.json")),
        Some(Manifest(serde_json::Value::Null))
    );
}

/// Where the reference model is silent, the strict reading of `hw_store.accept`: integers are JSON integers.
#[test]
fn manifest_values_have_strict_types() {
    let (bytes, m) = image("0.3.0", 0x1a);
    let refuse = |key: &str, v: serde_json::Value| {
        let mut bad = m.clone();
        bad.0[key] = v;
        let r = check_image(bytes.clone(), Some(&bad), 1).unwrap_err();
        assert_eq!(kinds(&r), ["manifest_mismatch"], "{key}");
        assert_eq!(r[0].detail, format!("differs: {key}"));
    };
    refuse("v", serde_json::json!(true));
    refuse("v", serde_json::json!(1.0));
    refuse("size", serde_json::json!(bytes.len() as f64));
    refuse("size", serde_json::json!(bytes.len().to_string()));
    refuse("chip_id", serde_json::json!("18"));
    refuse("rev_max", serde_json::json!(-1));
    refuse("version", serde_json::json!(3));
    refuse("project", serde_json::json!("M80FW"));
    refuse(
        "flash",
        serde_json::json!({"size_mb": 8, "mode": "DIO", "freq_mhz": 40}),
    );
    refuse("flash", serde_json::json!("8MB dio 40m"));
    refuse("proto", serde_json::json!(true));
    refuse(
        "build",
        serde_json::json!(format!("{}-hw\n", &hex(&elf(0x1a))[..16])),
    );
    refuse(
        "build",
        serde_json::json!(format!("{}-hw", &hex(&elf(0x1a))[..16].to_uppercase())),
    );
    // an extra key inside flash is ignored, as at the top level
    let mut extra = m.clone();
    extra.0["flash"]["spi_speed"] = serde_json::json!("fast");
    assert!(check_image(bytes.clone(), Some(&extra), 1).is_ok());
    // a proto that is not this service's is I8, after I7
    let mut p2 = m.clone();
    p2.0["proto"] = serde_json::json!(2);
    p2.0["v"] = serde_json::json!(2);
    let r = check_image(bytes.clone(), Some(&p2), 1).unwrap_err();
    assert_eq!(kinds(&r), ["manifest_mismatch", "image_proto"]);
    assert!(
        check_image(bytes, Some(&m), 2).is_err(),
        "proto_major is the service's"
    );
}

#[test]
fn versions_are_three_plain_numbers() {
    for v in [
        "00.1.0",
        "0.01.0",
        "0.1.01",
        " 0.1.0",
        "0.1.0 ",
        "0.1.0\n",
        "٠.١.٢",
        "0.1",
        "0.1.0.0",
        "0.1.0-dev",
        "+0.1.0",
        "",
        "0..1",
        "1.2.3a",
    ] {
        assert_eq!(version_key(v), None, "{v:?}");
    }
    assert_eq!(version_key("0.0.0"), Some((0, 0, 0)));
    assert_eq!(version_key("10.20.30"), Some((10, 20, 30)));
    assert!(
        version_key("0.10.0") > version_key("0.9.12"),
        "compared as numbers"
    );
    assert_eq!(
        split_build("1a2b3c4d5e6f7a8b-hw"),
        Some(("1a2b3c4d5e6f7a8b", "hw"))
    );
    for b in [
        "1a2b3c4d5e6f7a8b",
        "1a2b3c4d5e6f7a8-hw",
        "1A2B3C4D5E6F7A8B-hw",
        "1a2b3c4d5e6f7a8b-",
        "1a2b3c4d5e6f7a8b-HW",
    ] {
        assert_eq!(split_build(b), None, "{b}");
    }
}

#[test]
fn hw_espimage_cases_ported() {
    // tools/hw's own image tests: a good image, then each structural break
    let good = fake::app_image("m80fw", "0.3.0", elf(1));
    let img = parse_app_image(&good).unwrap();
    assert_eq!(img.size as usize, good.len());
    assert_eq!(
        build_id(img.desc.as_ref().unwrap()).unwrap(),
        hex(&elf(1))[..16]
    );
    let detail = |b: &[u8]| parse_app_image(b).unwrap_err().detail;
    let mut b = good.clone();
    b[1] = 0;
    assert_eq!(detail(&b), "implausible segment count 0");
    b[1] = 17;
    assert_eq!(detail(&b), "implausible segment count 17");
    let mut b = good.clone();
    b[23] = 0;
    assert_eq!(
        detail(&b),
        "image has no appended SHA-256 (hash_appended=0)"
    );
    let mut b = good.clone();
    let n = b.len();
    b[n - 1] ^= 1;
    assert_eq!(
        detail(&b),
        "appended SHA-256 does not match the image contents"
    );
    assert_eq!(detail(&good[..31]), "file too short to be an ESP image");
    let mut b = good.clone();
    b.extend_from_slice(&[0; 16]);
    assert_eq!(detail(&b), "16 unexpected trailing bytes after the image");
    let mut b = good.clone();
    b[28..32].copy_from_slice(&0x10_0000u32.to_le_bytes());
    assert_eq!(
        detail(&b),
        "segment 0 (1048576 bytes) runs past the end of the file"
    );
}

#[test]
fn the_previous_images_manifest_is_made_from_the_read_back_and_the_reported_build() {
    let model = fixture("manifest_previous_020.json");
    let bytes = fake::app_image("m80fw", "0.2.0", elf(0x20));
    let build = format!("{}-hw", &hex(&elf(0x20))[..16]);
    let m = read_back_manifest(&bytes, &build, 1).expect("kept");
    let keys = |v: &serde_json::Value| {
        let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    };
    assert_eq!(
        keys(&m.0),
        keys(&model),
        "the keys of fixtures/manifest_previous_020.json"
    );
    assert_eq!(m.0["made_by"], model["made_by"]);
    assert_eq!(
        (m.version(), m.build(), m.proto()),
        (Some("0.2.0"), Some(build.as_str()), Some(1))
    );
    // it is a manifest the image passes I7 with
    assert!(check_image(bytes.clone(), Some(&m), 1).is_ok());
    // not kept: another build reported, a malformed build, another project, a broken image
    assert_eq!(read_back_manifest(&bytes, "5d6e7f8091a2b3c4-hw", 1), None);
    assert_eq!(read_back_manifest(&bytes, "unknown", 1), None);
    let stock = fake::app_image("smartKeyboard", "0.13.4", elf(0x20));
    assert_eq!(read_back_manifest(&stock, &build, 1), None);
    assert_eq!(
        read_back_manifest(&bytes[..bytes.len() - 1], &build, 1),
        None
    );
}

#[test]
fn the_required_keys_are_the_contracts() {
    let doc = fixture("image_cases.json");
    let want: Vec<&str> = doc["constants"]["manifest_required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    assert_eq!(MANIFEST_REQUIRED.to_vec(), want);
    assert_eq!(
        doc["constants"]["test_hook_mark"]
            .as_str()
            .unwrap()
            .as_bytes(),
        m80_flash::image::TEST_HOOK_MARK
    );
    assert_eq!(
        doc["constants"]["app_max"].as_u64().unwrap(),
        u64::from(APP_MAX)
    );
}
