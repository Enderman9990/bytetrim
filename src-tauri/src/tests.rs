//! End-to-end checks on real files. The media tests need ffmpeg on the machine
//! and are skipped (loudly) without it.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use img_parts::ImageEXIF;
use lopdf::{dictionary, Document, Object, Stream};
use tokio_util::sync::CancellationToken;

use crate::ffmpeg::{self, Tools};
use crate::options::*;
use crate::{
    hidden, install, job, pages, pdf, photo, preview, probe, settings, share, shortcut, strip,
    update, video,
};

fn workdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bytetrim-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn options() -> TrimOptions {
    TrimOptions {
        mode: Mode::Target,
        target_mb: 1.0,
        crf: 23,
        encoder: Encoder::Auto,
        speed: Speed::Fast,
        resolution: None,
        fps: None,
        audio_bitrate: Some(128),
        audio_format: AudioFormat::Auto,
        container: Container::Keep,
        image_format: ImageFormat::Keep,
        image_quality: 80,
        pdf_quality: 80,
        pdf_dpi: None,
        pdf_grayscale: false,
        two_pass: true,
        strip_metadata: true,
        output_dir: None,
        clip_start: None,
        clip_end: None,
    }
}

/// A 40x20 JPEG carrying a camera make, GPS latitude and "rotate 90" flag.
fn tagged_jpeg(path: &Path) {
    use exif::experimental::Writer;
    use exif::{Field, In, Rational, Tag, Value};
    let fields = [
        Field {
            tag: Tag::Make,
            ifd_num: In::PRIMARY,
            value: Value::Ascii(vec![b"SecretCam".to_vec()]),
        },
        Field {
            tag: Tag::Orientation,
            ifd_num: In::PRIMARY,
            value: Value::Short(vec![6]),
        },
        Field {
            tag: Tag::GPSLatitude,
            ifd_num: In::PRIMARY,
            value: Value::Rational(vec![Rational { num: 51, denom: 1 }; 3]),
        },
    ];
    let mut writer = Writer::new();
    fields.iter().for_each(|f| writer.push_field(f));
    let mut tiff = Cursor::new(Vec::new());
    writer.write(&mut tiff, false).unwrap();

    let img = image::DynamicImage::new_rgb8(40, 20);
    let jpeg = photo::encode(&img, image::ImageFormat::Jpeg, 90).unwrap();
    let mut parts = img_parts::jpeg::Jpeg::from_bytes(jpeg.into()).unwrap();
    parts.set_exif(Some(tiff.into_inner().into()));
    fs::write(path, parts.encoder().bytes()).unwrap();
}

fn has_exif(path: &Path) -> bool {
    let data = fs::read(path).unwrap();
    exif::Reader::new()
        .read_from_container(&mut Cursor::new(data))
        .is_ok()
}

#[tokio::test]
async fn image_metadata_is_wiped_and_orientation_baked_in() {
    let dir = workdir("exif");
    let input = dir.join("photo.jpg");
    tagged_jpeg(&input);

    let info = probe::inspect(&input, Err(&String::new())).await;
    assert!(info.has_gps, "{info:?}");
    assert_eq!((info.width, info.height), (Some(20), Some(40)));

    for format in [
        ImageFormat::Keep,
        ImageFormat::Webp,
        ImageFormat::Png,
        ImageFormat::Jpeg,
    ] {
        let opts = TrimOptions {
            image_format: format,
            ..options()
        };
        let (out, _) = photo::process(&input, &opts).unwrap();
        assert!(!has_exif(&out), "{format:?} leaked EXIF");
        assert_eq!(image::image_dimensions(&out).unwrap(), (20, 40));
    }

    let keep = TrimOptions {
        strip_metadata: false,
        ..options()
    };
    let (out, _) = photo::process(&input, &keep).unwrap();
    assert!(has_exif(&out));
    assert!(input.exists() && out != input);
}

#[test]
fn bmp_tiff_and_webp_round_trip() {
    let dir = workdir("formats");
    for ext in ["bmp", "tiff", "webp", "png"] {
        let input = dir.join(format!("a.{ext}"));
        image::DynamicImage::new_rgb8(32, 16).save(&input).unwrap();
        let (out, _) = photo::process(&input, &options()).unwrap();
        assert_eq!(out.extension().unwrap(), ext);
        assert_eq!(image::image_dimensions(&out).unwrap(), (32, 16));
    }
}

#[test]
fn heic_decodes_to_jpeg() {
    let dir = workdir("heic");
    let input = dir.join("iphone.heic");
    fs::write(&input, include_bytes!("../testdata/flat_red_64.heic")).unwrap();
    let (out, note) = photo::process(&input, &options()).unwrap();
    assert_eq!(out.extension().unwrap(), "jpg");
    assert_eq!(note.as_deref(), Some("HEIC saved as JPEG"));
    let pixel = image::open(&out).unwrap().to_rgb8()[(32, 32)];
    assert!(
        pixel[0] > 200 && pixel[1] < 60 && pixel[2] < 60,
        "{pixel:?}"
    );
}

#[test]
fn pdf_metadata_is_removed_and_jpegs_shrink() {
    let dir = workdir("pdf");
    let input = dir.join("doc.pdf");

    let noisy = image::RgbImage::from_fn(300, 300, |x, y| {
        image::Rgb([(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8])
    });
    let jpeg = photo::encode(&noisy.into(), image::ImageFormat::Jpeg, 100).unwrap();

    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let image_id = doc.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 300, "Height" => 300,
        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
        jpeg,
    ));
    // Drawn two inches square, so the 300 px image sits at 150 DPI.
    let draw = doc.add_object(Stream::new(
        dictionary! {},
        b"q 144 0 0 144 0 0 cm /Im0 Do Q".to_vec(),
    ));
    let page = doc.add_object(
        dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => draw,
        "MediaBox" => vec![0.into(), 0.into(), 300.into(), 300.into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => image_id } } },
    );
    doc.objects.insert(
        pages_id,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] },
        ),
    );
    let xmp = doc.add_object(Stream::new(
        dictionary! { "Type" => "Metadata" },
        b"SecretAuthorXmp".to_vec(),
    ));
    let catalog =
        doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id, "Metadata" => xmp });
    let info = doc.add_object(dictionary! { "Author" => Object::string_literal("SecretAuthor") });
    doc.trailer.set("Root", catalog);
    doc.trailer.set("Info", info);
    doc.save(&input).unwrap();

    assert!(pdf::inspect(&input)
        .unwrap()
        .tags
        .contains(&"Author".to_string()));
    let opts = TrimOptions {
        pdf_quality: 40,
        ..options()
    };
    let (out, _) = pdf::process(&input, &opts).unwrap();
    let cleaned = pdf::inspect(&out).unwrap();
    assert_eq!(cleaned.pages, 1);
    assert!(cleaned.tags.is_empty(), "{:?}", cleaned.tags);
    let bytes = fs::read(&out).unwrap();
    assert!(!bytes.windows(12).any(|w| w == b"SecretAuthor"));
    assert!(bytes.len() < fs::metadata(&input).unwrap().len() as usize);

    let image = |path: &Path| {
        let doc = Document::load(path).unwrap();
        let dict = doc
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .find(|s| s.dict.has(b"Width"))
            .unwrap()
            .dict
            .clone();
        (
            dict.get(b"Width").unwrap().as_i64().unwrap(),
            dict.get(b"ColorSpace").unwrap().as_name().unwrap().to_vec(),
        )
    };
    assert_eq!(image(&out), (300, b"DeviceRGB".to_vec()));
    let opts = TrimOptions {
        pdf_dpi: Some(72),
        pdf_grayscale: true,
        ..options()
    };
    let (out, _) = pdf::process(&input, &opts).unwrap();
    assert_eq!(image(&out), (144, b"DeviceGray".to_vec()));
}

fn tools() -> Option<Tools> {
    let tools = ffmpeg::resolve(std::env::var("BYTETRIM_FFMPEG").ok().as_deref());
    if tools.is_err() {
        eprintln!("SKIPPED: ffmpeg not found");
    }
    tools.ok()
}

async fn make(tools: &Tools, path: &Path, args: &[&str]) {
    let mut all = vec!["-v", "error", "-y"];
    all.extend_from_slice(args);
    all.push(path.to_str().unwrap());
    ffmpeg::output(&tools.ffmpeg, &all).await.unwrap();
}

async fn run(tools: &Tools, input: &Path, opts: &TrimOptions) -> (PathBuf, u64) {
    let kind = probe::kind_of(input).unwrap();
    let cancel = CancellationToken::new();
    let (out, _) = video::process(tools, input, kind, opts, &cancel, &|p, _| {
        assert!((0.0..=100.0).contains(&p));
    })
    .await
    .unwrap_or_else(|e| panic!("{}: {e}", input.display()));
    let size = fs::metadata(&out).unwrap().len();
    (out, size)
}

const CLIP: [&str; 8] = [
    "-f",
    "lavfi",
    "-i",
    "testsrc2=size=1280x720:rate=60:duration=8,noise=alls=40:allf=t",
    "-f",
    "lavfi",
    "-i",
    "sine=frequency=440:duration=8",
];

#[tokio::test(flavor = "multi_thread")]
async fn video_lands_under_target_for_every_encoder_and_container() {
    let Some(tools) = tools() else { return };
    let dir = workdir("video");
    let input = dir.join("clip.mp4");
    let mut args = CLIP.to_vec();
    args.extend([
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-metadata",
        "location=+51.5000-000.1200/",
    ]);
    make(&tools, &input, &args).await;
    let media = probe::probe(&tools, &input).await.unwrap();
    assert!(media.has_gps);

    for (encoder, container, two_pass) in [
        (Encoder::Auto, Container::Mp4, true),
        (Encoder::Auto, Container::Mp4, false),
        (Encoder::H265, Container::Mkv, true),
        (Encoder::Av1, Container::Mp4, true),
        (Encoder::Auto, Container::Webm, true),
    ] {
        let opts = TrimOptions {
            encoder,
            container,
            two_pass,
            target_mb: 1.5,
            ..options()
        };
        let (out, size) = run(&tools, &input, &opts).await;
        eprintln!("{encoder:?} {container:?} two_pass={two_pass}: {size} bytes");
        assert!(size <= 1_500_000, "{encoder:?} overshot: {size}");
        assert!(size > 600_000, "{encoder:?} wasted the budget: {size}");
        let media = probe::probe(&tools, &out).await.unwrap();
        assert!(!media.has_gps, "location survived");
    }

    let opts = TrimOptions {
        mode: Mode::Crf,
        crf: 30,
        resolution: Some(480),
        fps: Some(30),
        audio_bitrate: None,
        ..options()
    };
    let (out, _) = run(&tools, &input, &opts).await;
    let media = probe::probe(&tools, &out).await.unwrap();
    let stream = media.video.unwrap();
    assert_eq!((stream.width, stream.height), (854, 480));
    assert!((stream.fps - 30.0).abs() < 0.5);
    assert!(!media.has_audio);
}

#[tokio::test(flavor = "multi_thread")]
async fn extra_video_containers() {
    let Some(tools) = tools() else { return };
    let dir = workdir("containers");
    for (ext, expected) in [
        ("avi", "avi"),
        ("ts", "ts"),
        ("flv", "flv"),
        ("m4v", "mp4"),
        ("wmv", "mp4"),
        ("mov", "mov"),
        ("webm", "webm"),
    ] {
        let input = dir.join(format!("in_{ext}.{ext}"));
        let mut args = CLIP.to_vec();
        // Give ffmpeg an explicit muxer for .m4v, which defaults to raw video.
        if ext == "m4v" {
            args.extend(["-c:v", "libx264", "-c:a", "aac", "-f", "mp4"]);
        }
        if ext == "webm" {
            args.extend(["-deadline", "realtime", "-cpu-used", "8", "-b:v", "3M"]);
        }
        make(&tools, &input, &args).await;
        let (out, size) = run(&tools, &input, &options()).await;
        eprintln!("{ext}: {size} bytes");
        assert_eq!(out.extension().unwrap(), expected);
        assert!(size <= 1_000_000, "{ext} overshot: {size}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn audio_formats() {
    let Some(tools) = tools() else { return };
    let dir = workdir("audio");
    for (ext, expected) in [
        ("mp3", "mp3"),
        ("wav", "mp3"),
        ("flac", "mp3"),
        ("m4a", "m4a"),
        ("aac", "aac"),
        ("ogg", "ogg"),
        ("opus", "opus"),
    ] {
        let input = dir.join(format!("in_{ext}.{ext}"));
        make(
            &tools,
            &input,
            &["-f", "lavfi", "-i", "sine=frequency=440:duration=20"],
        )
        .await;
        let opts = TrimOptions {
            target_mb: 0.2,
            ..options()
        };
        let (out, size) = run(&tools, &input, &opts).await;
        eprintln!("{ext}: {size} bytes");
        assert_eq!(out.extension().unwrap(), expected);
        assert!(size <= 200_000, "{ext} overshot: {size}");
    }
}

#[tokio::test]
async fn cancel_and_failure_leave_no_output_behind() {
    let Some(tools) = tools() else { return };
    let dir = workdir("cancel");
    let input = dir.join("clip.mp4");
    make(&tools, &input, &CLIP).await;
    let cancel = CancellationToken::new();
    cancel.cancel();
    let kind = probe::Kind::Video;
    let result = video::process(&tools, &input, kind, &options(), &cancel, &|_, _| {}).await;
    assert_eq!(result.unwrap_err(), ffmpeg::CANCELLED);

    let impossible = TrimOptions {
        target_mb: 0.001,
        ..options()
    };
    let cancel = CancellationToken::new();
    assert!(
        video::process(&tools, &input, kind, &impossible, &cancel, &|_, _| {})
            .await
            .is_err()
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
}

#[tokio::test]
async fn stripping_keeps_pixels_and_drops_metadata() {
    let dir = workdir("strip");
    let input = dir.join("photo.jpg");
    tagged_jpeg(&input);
    let opts = TrimOptions {
        mode: Mode::Strip,
        ..options()
    };
    let (out, _) = strip::image(&input, &opts).unwrap();
    let info = probe::inspect(&out, Err(&String::new())).await;
    assert!(!info.has_gps);
    assert!(info.metadata_tags.iter().all(|t| t == "EXIF"), "{info:?}");
    // The rotation flag survives, and the compressed data is untouched.
    assert_eq!((info.width, info.height), (Some(20), Some(40)));
    let pixels = |p: &Path| image::open(p).unwrap().to_rgb8().into_raw();
    assert_eq!(pixels(&input), pixels(&out));

    for ext in ["png", "webp", "bmp", "tiff"] {
        let input = dir.join(format!("b.{ext}"));
        image::DynamicImage::new_rgb8(12, 8).save(&input).unwrap();
        let (out, _) = strip::image(&input, &opts).unwrap();
        assert_eq!(pixels(&input), pixels(&out), "{ext}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stripping_video_and_audio_copies_the_streams() {
    let Some(tools) = tools() else { return };
    let dir = workdir("strip-media");
    let input = dir.join("clip.mp4");
    let mut args = CLIP.to_vec();
    args.extend(["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]);
    args.extend(["-metadata", "location=+51.5000-000.1200/"]);
    make(&tools, &input, &args).await;
    let opts = TrimOptions {
        mode: Mode::Strip,
        ..options()
    };
    let (out, size) = run(&tools, &input, &opts).await;
    assert!(!probe::probe(&tools, &out).await.unwrap().has_gps);
    let original = fs::metadata(&input).unwrap().len();
    assert!(
        size.abs_diff(original) < original / 20,
        "{size} vs {original}"
    );

    for ext in ["mp3", "m4a", "flac", "opus", "wav"] {
        let input = dir.join(format!("a.{ext}"));
        let source = [
            "-f",
            "lavfi",
            "-i",
            "sine=duration=3",
            "-metadata",
            "artist=Secret",
        ];
        make(&tools, &input, &source).await;
        let (out, _) = run(&tools, &input, &opts).await;
        assert_eq!(out.extension().unwrap(), ext);
        let media = probe::probe(&tools, &out).await.unwrap();
        assert!(!media.tags.iter().any(|t| t == "Artist"), "{ext}");
    }
}

async fn http(url: &str, path: &str, range: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let host = url.split('/').nth(2).unwrap();
    let mut stream = tokio::net::TcpStream::connect(host).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{range}\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut body = Vec::new();
    stream.read_to_end(&mut body).await.unwrap();
    String::from_utf8_lossy(&body).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn share_serves_only_the_chosen_files() {
    let dir = workdir("share");
    let file = dir.join("hello world.txt");
    fs::write(&file, "0123456789").unwrap();
    fs::write(dir.join("private.txt"), "secret").unwrap();
    let server = share::serve(vec![file], None).await.unwrap();
    let url = server.url.clone();
    let base = format!("/{}", url.split('/').nth(3).unwrap());

    let page = http(&url, &format!("{base}/"), "").await;
    assert!(page.contains("hello world.txt"));
    let whole = http(&url, &format!("{base}/0"), "").await;
    assert!(whole.ends_with("\r\n\r\n0123456789"), "{whole}");
    assert!(whole.contains("filename*=UTF-8''hello%20world.txt"));
    let part = http(&url, &format!("{base}/0"), "Range: bytes=2-4\r\n").await;
    assert!(
        part.starts_with("HTTP/1.1 206") && part.ends_with("234"),
        "{part}"
    );
    for path in [
        "/",
        "/0",
        "/wrong/0",
        &format!("{base}/1"),
        &format!("{base}/../private.txt"),
    ] {
        assert!(
            http(&url, path, "").await.starts_with("HTTP/1.1 404"),
            "{path}"
        );
    }
    // The whole file and its last piece count; a middle piece does not.
    assert_eq!(server.stats.status().downloads, 1);
    http(&url, &format!("{base}/0"), "Range: bytes=5-\r\n").await;
    assert_eq!(server.stats.status().downloads, 2);

    server.stats.last_for(Some(std::time::Duration::ZERO));
    assert!(server.stats.status().expired);
    for path in [format!("{base}/"), format!("{base}/0")] {
        let gone = http(&url, &path, "").await;
        assert!(
            gone.starts_with("HTTP/1.1 410") && !gone.contains("0123456789"),
            "{gone}"
        );
    }
    assert!(http(&url, "/wrong/0", "").await.starts_with("HTTP/1.1 404"));
    server
        .stats
        .last_for(Some(std::time::Duration::from_secs(60)));
    assert!(http(&url, &format!("{base}/0"), "")
        .await
        .ends_with("0123456789"));
    drop(server);
}

/// Needs the network and fetches ~200 MB; CI runs it on every platform.
#[test]
#[ignore]
fn downloads_working_tools() {
    let dir = std::env::var_os("BYTETRIM_TOOLS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| workdir("install"));
    for (tool, name, flag) in [
        (install::Tool::Ffmpeg, "ffmpeg", "-version"),
        (install::Tool::Ffmpeg, "ffprobe", "-version"),
        (install::Tool::Cloudflared, "cloudflared", "--version"),
    ] {
        let path = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        if !path.exists() {
            install::download(tool, &dir, &|_| {}).unwrap();
        }
        let status = std::process::Command::new(&path).arg(flag).status();
        assert!(status.unwrap().success(), "{name}");
    }
}

fn sha256(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn update_is_offered_only_when_newer_and_verifiable() {
    let target = update::Target::Deb;
    let json = |tag: &str, digest: &str| {
        format!(
            r#"{{"tag_name":"{tag}","assets":[{{"name":"ByteTrim_amd64.deb",
            "browser_download_url":"https://example.invalid/a.deb","digest":{digest}}}]}}"#
        )
    };
    let good = json("v1.10.0", r#""sha256:ab""#);
    let release = update::parse(&good, "1.9.3", &target).unwrap().unwrap();
    assert_eq!(
        (release.version.as_str(), release.sha256.as_str()),
        ("1.10.0", "ab")
    );
    assert_eq!(update::parse(&good, "1.10.0", &target).unwrap(), None);
    assert_eq!(update::parse(&good, "2.0.0", &target).unwrap(), None);
    assert!(update::parse(&json("v2.0.0", "null"), "1.0.0", &target).is_err());
    let other = update::Target::Bundle("x.app".into());
    assert!(update::parse(&good, "1.0.0", &other).is_err());
}

/// The real download, checksum and swap, against a local server.
#[tokio::test(flavor = "multi_thread")]
async fn update_replaces_the_app_only_when_the_checksum_matches() {
    let dir = workdir("update");
    let payload = b"new program".to_vec();
    let asset = dir.join("asset.bin");
    fs::write(&asset, &payload).unwrap();

    // A macOS update is a tarred .app folder.
    let archive = dir.join("asset.tar.gz");
    let gz = flate2::write::GzEncoder::new(
        fs::File::create(&archive).unwrap(),
        flate2::Compression::fast(),
    );
    let mut tar = tar::Builder::new(gz);
    tar.append_path_with_name(&asset, "ByteTrim.app/program")
        .unwrap();
    tar.into_inner().unwrap().finish().unwrap();
    let tarred = fs::read(&archive).unwrap();

    let server = share::serve(vec![asset, archive], None).await.unwrap();
    let release = |index: usize, sha256: String| update::Release {
        version: "9.9.9".into(),
        url: format!("{}{index}", server.url),
        sha256,
    };
    let program = dir.join("ByteTrim.bin");
    let bundle = dir.join("Installed.app");
    fs::write(&program, "old program").unwrap();
    fs::create_dir(&bundle).unwrap();
    fs::write(bundle.join("program"), "old program").unwrap();

    let file = update::Target::File(program.clone());
    let app = update::Target::Bundle(bundle.clone());
    let cases = [
        (file, release(0, sha256(&payload)), program.clone()),
        (app, release(1, sha256(&tarred)), bundle.join("program")),
    ];
    for (target, good, installed) in cases {
        let bad = update::Release {
            sha256: sha256(b"something else"),
            ..good.clone()
        };
        let t = target.clone();
        let result = tokio::task::spawn_blocking(move || update::apply(&bad, &t, &|_| {}));
        assert!(result.await.unwrap().unwrap_err().contains("checksum"));
        assert_eq!(fs::read_to_string(&installed).unwrap(), "old program");

        let result = tokio::task::spawn_blocking(move || update::apply(&good, &target, &|_| {}));
        result.await.unwrap().unwrap();
        assert_eq!(fs::read(&installed).unwrap(), payload);
    }
}

#[test]
fn shortcut_is_written_once() {
    let dir = workdir("shortcut");
    let program = std::env::current_exe().unwrap();
    shortcut::write(&dir, &program, None).unwrap();
    shortcut::write(&dir, &program, None).unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    #[cfg(windows)]
    {
        let out = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "(New-Object -ComObject WScript.Shell).CreateShortcut($env:BT_LINK).TargetPath",
            ])
            .env("BT_LINK", dir.join("ByteTrim.lnk"))
            .output()
            .unwrap();
        let target = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            PathBuf::from(target.trim()).file_name(),
            program.file_name()
        );
    }
}

#[cfg(unix)]
#[test]
fn old_shortcuts_are_replaced_and_deleted_ones_stay_deleted() {
    let dir = workdir("shortcut-upgrade");
    let (data, desktop) = (dir.join("data"), dir.join("desktop"));
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&desktop).unwrap();
    let program = std::env::current_exe().unwrap();
    fs::write(data.join("shortcut-created"), b"").unwrap();

    // What 1.0.1 left behind.
    let link = desktop.join(if cfg!(target_os = "macos") {
        "ByteTrim"
    } else {
        "ByteTrim.desktop"
    });
    if cfg!(target_os = "macos") {
        std::os::unix::fs::symlink("/nowhere/ByteTrim.app", &link).unwrap();
    } else {
        fs::write(&link, "[Desktop Entry]\nName=ByteTrim\nExec=/nowhere\n").unwrap();
    }

    shortcut::refresh(&data, &desktop, &program);
    if cfg!(target_os = "macos") {
        assert_eq!(fs::read_link(&link).unwrap(), program);
    } else {
        let text = fs::read_to_string(&link).unwrap();
        assert!(text.contains(&program.display().to_string()) && text.contains("Icon="));
    }

    fs::remove_file(&link).unwrap();
    fs::remove_file(data.join("shortcut-v2")).unwrap();
    shortcut::refresh(&data, &desktop, &program);
    assert!(fs::symlink_metadata(&link).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn clips_are_cut_in_every_mode() {
    let Some(tools) = tools() else { return };
    let dir = workdir("clip");
    let input = dir.join("clip.mp4");
    let mut args = CLIP.to_vec();
    args.extend([
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-g",
        "30",
        "-c:a",
        "aac",
    ]);
    make(&tools, &input, &args).await;

    for mode in [Mode::Target, Mode::Crf, Mode::Strip] {
        let opts = TrimOptions {
            mode,
            clip_start: Some(2.0),
            clip_end: Some(5.0),
            ..options()
        };
        let (out, _) = run(&tools, &input, &opts).await;
        let length = probe::probe(&tools, &out).await.unwrap().duration.unwrap();
        assert!((length - 3.0).abs() < 0.6, "{mode:?}: {length}");
    }

    let backwards = TrimOptions {
        clip_start: Some(5.0),
        clip_end: Some(2.0),
        ..options()
    };
    let cancel = CancellationToken::new();
    let kind = probe::Kind::Video;
    let result = video::process(&tools, &input, kind, &backwards, &cancel, &|_, _| {}).await;
    assert!(result.unwrap_err().contains("end after"));
}

#[test]
fn settings_round_trip_and_reject_garbage() {
    let file = workdir("settings").join("nested").join("settings.json");
    assert_eq!(settings::load(&file), "{}");
    settings::save(&file, r#"{"bytetrim.theme":"\"dark\""}"#).unwrap();
    settings::save(&file, r#"{"bytetrim.theme":"\"light\""}"#).unwrap();
    assert!(settings::save(&file, "not json").is_err());
    assert!(settings::load(&file).contains("light"));
}

#[tokio::test(flavor = "multi_thread")]
async fn files_never_grow_unless_a_conversion_was_asked_for() {
    let dir = workdir("nogrow");
    let cancel = CancellationToken::new();
    // A heavily compressed JPEG gets bigger when re-encoded at quality 80.
    let photo_path = dir.join("tiny.jpg");
    let noisy = image::RgbImage::from_fn(200, 200, |x, y| {
        image::Rgb([(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8])
    });
    fs::write(
        &photo_path,
        photo::encode(&noisy.into(), image::ImageFormat::Jpeg, 15).unwrap(),
    )
    .unwrap();
    let none = String::new();
    let kind = probe::Kind::Image;
    let (out, note) = job::run(
        Err(&none),
        &photo_path,
        kind,
        &options(),
        &cancel,
        &|_, _| {},
    )
    .await
    .unwrap();
    let size = |p: &Path| fs::metadata(p).unwrap().len();
    assert!(size(&out) <= size(&photo_path));
    assert!(note.unwrap().starts_with("Already small"));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);

    let Some(tools) = tools() else { return };
    for (name, extra) in [("clip.mp4", "-c:v"), ("clip.mov", "-c:v")] {
        let input = dir.join(name);
        let mut args = CLIP.to_vec();
        args.extend([
            extra, "libx264", "-preset", "veryslow", "-b:v", "150k", "-c:a", "aac",
        ]);
        make(&tools, &input, &args).await;
        for mode in [Mode::Target, Mode::Crf] {
            let opts = TrimOptions {
                mode,
                target_mb: 9.5,
                container: Container::Mp4,
                crf: 18,
                ..options()
            };
            let kind = probe::Kind::Video;
            let (out, _) = job::run(Ok(&tools), &input, kind, &opts, &cancel, &|_, _| {})
                .await
                .unwrap();
            assert!(size(&out) <= size(&input) + 1024, "{name} {mode:?} grew");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn very_low_targets_scale_down_instead_of_refusing() {
    let Some(tools) = tools() else { return };
    let dir = workdir("lowtarget");
    let input = dir.join("clip.mp4");
    let mut args = CLIP.to_vec();
    args.extend(["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"]);
    make(&tools, &input, &args).await;
    for target_mb in [0.5, 0.15] {
        let opts = TrimOptions {
            target_mb,
            resolution: Some(0),
            ..options()
        };
        let (out, size) = run(&tools, &input, &opts).await;
        assert!(size as f64 <= target_mb * 1e6, "{target_mb}: {size}");
        let media = probe::probe(&tools, &out).await.unwrap();
        assert!(media.video.unwrap().height < 720);
    }

    let impossible = TrimOptions {
        target_mb: 0.005,
        ..options()
    };
    let cancel = CancellationToken::new();
    let kind = probe::Kind::Video;
    let error = video::process(&tools, &input, kind, &impossible, &cancel, &|_, _| {})
        .await
        .unwrap_err();
    assert!(error.contains("at least 0."), "{error}");
}

#[test]
fn update_folder_is_new_and_private() {
    let parent = std::env::temp_dir();
    let first = crate::update::private_dir(&parent).unwrap();
    let second = crate::update::private_dir(&parent).unwrap();
    assert_ne!(first, second);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&first).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
    std::fs::remove_dir(first).unwrap();
    std::fs::remove_dir(second).unwrap();
}

/// One test, because previews share a folder and each clears the last.
#[tokio::test(flavor = "multi_thread")]
async fn every_video_format_can_be_previewed() {
    let Some(tools) = tools() else { return };
    let dir = workdir("preview");
    let cancel = tokio_util::sync::CancellationToken::new();
    let quiet = |_: f64, _: &str| {};
    for ext in [
        "mp4", "mov", "mkv", "webm", "avi", "m4v", "ts", "flv", "wmv",
    ] {
        let input = dir.join(format!("source.{ext}"));
        let made = std::process::Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=640x360:rate=30")
            .args(["-f", "lavfi", "-i", "sine", "-t", "12"])
            .arg(&input)
            .status()
            .unwrap();
        assert!(made.success(), "could not make a {ext} source");

        let mut o = options();
        o.target_mb = 0.6;
        o.container = Container::Keep;
        let shown = preview::make(&tools, &input, &o, None, &cancel, &quiet)
            .await
            .unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert!((shown.length - 5.0).abs() < 0.1, "{ext}: {}", shown.length);
        for which in ["before", "after"] {
            let file = preview::file(shown.id, which).unwrap();
            let media = probe::probe(&tools, &file).await.unwrap();
            let seconds = media.duration.unwrap();
            assert!((4.0..6.5).contains(&seconds), "{ext} {which}: {seconds}s");
        }
    }
    // Nothing is written next to the source.
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 9);
    assert!(preview::file(1, "../x").is_err());
    preview::clear();
}

#[test]
fn right_click_arguments_are_read() {
    let here = std::env::current_exe().unwrap().display().to_string();
    let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        crate::integrate::requested(&args(&["app", "--compress", &here, "/no/such"])),
        vec![here.clone()]
    );
    assert!(crate::integrate::requested(&args(&["app", &here])).is_empty());
}

#[cfg(unix)]
#[test]
fn right_click_entries_are_added_and_removed() {
    let home = workdir("context");
    let program = Path::new("/opt/it's here/ByteTrim.AppImage");
    crate::integrate::apply(true, program, &home).unwrap();
    let entries = crate::integrate::entries(program, &home);
    for (path, _) in &entries {
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains("{script}") && !text.contains("{label}"));
    }
    crate::integrate::apply(false, program, &home).unwrap();
    assert!(entries.iter().all(|(path, _)| !path.exists()));
}

#[test]
fn image_preview_returns_both_pictures_and_leaves_nothing_behind() {
    let dir = workdir("image-preview");
    for ext in ["png", "tiff", "bmp", "jpg"] {
        let input = dir.join(format!("shot.{ext}"));
        image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([x as u8 * 4, y as u8 * 5, 90]))
            .save(&input)
            .unwrap();
        let shown = crate::extras::image_preview(&input, &options()).unwrap();
        assert!(shown.before.starts_with("data:image/"), "{ext}");
        assert!(shown.after.starts_with("data:image/"), "{ext}");
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_gets_thumbnails() {
    let Some(tools) = tools() else { return };
    let input = workdir("thumbs").join("clip.mp4");
    let made = std::process::Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=30",
        ])
        .args(["-t", "6"])
        .arg(&input)
        .status()
        .unwrap();
    assert!(made.success());
    let frames = crate::extras::thumbnails(&tools, &input, 6.0, 10)
        .await
        .unwrap();
    assert_eq!(frames.len(), 10);
}

#[test]
fn ffmpeg_lists_are_read() {
    let encoders = " V..... = Video\n V....D libx264  H.264\n A....D aac  AAC\n";
    let (video, audio) = crate::convert::parse_encoders(encoders);
    assert_eq!(
        (video, audio),
        (vec!["libx264".to_string()], vec!["aac".to_string()])
    );
    let muxers = "Formats:\n D.. = Demuxing\n ---\n  E  matroska        Matroska\n  E  hls             Apple HLS\n  Ed sdl,sdl2        SDL2 output\n";
    assert_eq!(
        crate::convert::parse_muxers(muxers),
        vec![("matroska".into(), "Matroska".into())]
    );
}

/// Every common target this FFmpeg offers, from one short clip.
#[tokio::test(flavor = "multi_thread")]
async fn converts_to_every_offered_format() {
    let Some(tools) = tools() else { return };
    let dir = workdir("convert");
    let source = dir.join("source.mp4");
    let made = std::process::Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=321x240:rate=25",
        ])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=sample_rate=48000",
            "-t",
            "2",
            "-pix_fmt",
            "yuv444p",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(made.success());

    let offered = crate::convert::capabilities(&tools).await.unwrap();
    let cancel = tokio_util::sync::CancellationToken::new();
    let quiet = |_: f64, _: &str| {};
    let run = |target: &str| crate::convert::ConvertOptions {
        target: target.to_string(),
        video_codec: String::new(),
        audio_codec: String::new(),
        quality: "balanced".into(),
        output_dir: None,
    };
    let mut failed = Vec::new();
    let mut done = 0;
    for target in offered.targets.iter().filter(|t| t.group != "Other") {
        match crate::convert::convert(&tools, &source, &run(&target.id), &cancel, &quiet).await {
            Ok(out) => {
                assert!(fs::metadata(&out).unwrap().len() > 0, "{}", target.id);
                done += 1;
            }
            Err(e) => failed.push(format!("{}: {e}", target.id)),
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    assert!(done >= 20, "only {done} formats were offered");
    // One from the long list, chosen by muxer name.
    assert!(offered.targets.iter().any(|t| t.id == "f:matroska"));
    let other = crate::convert::convert(&tools, &source, &run("f:matroska"), &cancel, &quiet)
        .await
        .unwrap();
    assert_eq!(other.extension().unwrap(), "mkv");
}

#[test]
fn converter_folders_become_their_files() {
    let dir = workdir("expand");
    fs::write(dir.join("a.mp4"), b"x").unwrap();
    fs::write(dir.join("b.pdf"), b"x").unwrap();
    let odd = dir.join("c.xyz");
    fs::write(&odd, b"x").unwrap();
    let found = crate::probe::expand(&[dir.display().to_string()]);
    assert_eq!(found, vec![dir.join("a.mp4")]);
    // A file named directly is left to FFmpeg, whatever it is called.
    assert_eq!(
        crate::probe::expand(&[odd.display().to_string()]),
        vec![odd]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn quick_video_tools_work() {
    use crate::edit::{process, EditOptions, Tool};
    let Some(tools) = tools() else { return };
    let dir = workdir("edit");
    let source = dir.join("clip.mp4");
    let made = std::process::Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=25",
        ])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=sample_rate=48000",
            "-t",
            "3",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(made.success());
    let cancel = tokio_util::sync::CancellationToken::new();
    let quiet = |_: f64, _: &str| {};
    let options = |tool| EditOptions {
        tool,
        rotate: 0,
        flip: false,
        crop: [0.0; 4],
        size: None,
        clip_start: None,
        clip_end: None,
        strip_metadata: true,
        output_dir: None,
    };

    let muted = process(&tools, &source, &options(Tool::Mute), &cancel, &quiet)
        .await
        .unwrap();
    assert!(!crate::probe::probe(&tools, &muted).await.unwrap().has_audio);
    let sound = process(&tools, &source, &options(Tool::Audio), &cancel, &quiet)
        .await
        .unwrap();
    assert_eq!(sound.extension().unwrap(), "mp3");
    assert!(fs::metadata(&sound).unwrap().len() > 0);

    let mut gif = options(Tool::Gif);
    gif.clip_start = Some(1.0);
    gif.clip_end = Some(2.0);
    let gif = process(&tools, &source, &gif, &cancel, &quiet)
        .await
        .unwrap();
    assert!(fs::metadata(&gif).unwrap().len() > 0);

    // Turned on its side, a quarter cut off the left, then capped at 144.
    let mut turn = options(Tool::Transform);
    turn.rotate = 90;
    turn.crop = [25.0, 0.0, 0.0, 0.0];
    turn.size = Some(144);
    let turned = process(&tools, &source, &turn, &cancel, &quiet)
        .await
        .unwrap();
    let video = crate::probe::probe(&tools, &turned)
        .await
        .unwrap()
        .video
        .unwrap();
    assert_eq!(video.width, 144);
    assert!((338..=342).contains(&video.height), "{}", video.height);

    let nothing = process(&tools, &source, &options(Tool::Transform), &cancel, &quiet).await;
    assert!(nothing.is_err());
}

#[cfg(windows)]
#[test]
fn installed_version_is_corrected_only_for_this_copy() {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let record = format!(r"Software\ByteTrimTest-{}", std::process::id());
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = user.create_subkey(&record).unwrap();
    key.set_value("InstallLocation", &"\"C:\\Apps\\ByteTrim\"")
        .unwrap();
    key.set_value("DisplayVersion", &"1.0.0").unwrap();
    let version = || key.get_value::<String, _>("DisplayVersion").unwrap();
    let fix =
        |folder: &str| crate::installed::correct(&record, Path::new(folder), "1.0.6").unwrap();

    assert!(!fix(r"C:\Users\me\Downloads"));
    assert_eq!(version(), "1.0.0");
    assert!(fix(r"c:\apps\bytetrim"));
    assert_eq!(version(), "1.0.6");
    assert!(!fix(r"C:\Apps\ByteTrim"));

    user.delete_subkey_all(&record).unwrap();
    assert!(!fix(r"C:\Apps\ByteTrim"));
}

#[test]
fn downloaded_tools_are_checked_again_after_a_week() {
    use crate::install::{stale, Tool};
    let dir = workdir("stale");
    let now = std::time::SystemTime::now();
    let week = std::time::Duration::from_secs(7 * 24 * 60 * 60 + 60);
    // Nothing of ours to replace.
    assert!(!stale(Tool::Cloudflared, &dir, now));
    let name = format!("cloudflared{}", std::env::consts::EXE_SUFFIX);
    fs::write(dir.join(name), b"x").unwrap();
    // A copy from before checks were recorded is due at once.
    assert!(stale(Tool::Cloudflared, &dir, now));
    fs::write(dir.join("cloudflared.source"), b"abc").unwrap();
    assert!(!stale(Tool::Cloudflared, &dir, now));
    assert!(stale(Tool::Cloudflared, &dir, now + week));
}

fn noise(width: u32, height: u32) -> image::RgbImage {
    let mut seed = 7u32;
    image::RgbImage::from_fn(width, height, |_, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let [r, g, b, _] = seed.to_le_bytes();
        image::Rgb([r, g, b])
    })
}

#[test]
fn images_are_brought_under_the_size_limit() {
    let dir = workdir("image-limit");
    for (ext, mb) in [("jpg", 0.1), ("webp", 0.1), ("png", 0.1), ("jpg", 0.02)] {
        let input = dir.join(format!("big-{mb}.{ext}"));
        image::DynamicImage::ImageRgb8(noise(800, 600))
            .save(&input)
            .unwrap();
        let opts = TrimOptions {
            target_mb: mb,
            ..options()
        };
        let (out, note) = photo::process(&input, &opts).unwrap();
        let size = fs::metadata(&out).unwrap().len();
        assert!(
            size <= video::target_bytes(mb).unwrap(),
            "{ext} {mb}: {size} {note:?}"
        );
        assert!(note.is_some(), "{ext}: the change should be mentioned");
    }
}

/// A PDF whose page `n` is `100 + n` points wide, each drawing its own picture
/// from one list shared by all of them.
fn numbered_pdf(path: &Path, pages: i64, side: u32) {
    let mut doc = Document::with_version("1.5");
    let root = doc.new_object_id();
    let mut shared = lopdf::Dictionary::new();
    let mut kids = Vec::new();
    for n in 1..=pages {
        let jpeg = photo::encode(&noise(side, side).into(), image::ImageFormat::Jpeg, 95).unwrap();
        let picture = doc.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => side as i64,
            "Height" => side as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
            "Filter" => "DCTDecode", "Marker" => n },
            jpeg,
        ));
        shared.set(format!("Im{n}"), picture);
    }
    let shared = doc.add_object(dictionary! { "XObject" => shared });
    for n in 1..=pages {
        let draw = doc.add_object(Stream::new(
            dictionary! {},
            format!("q 100 0 0 100 0 0 cm /Im{n} Do Q").into_bytes(),
        ));
        let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => root,
        "Contents" => draw });
        kids.push(Object::from(page));
    }
    // Size and resources are inherited, which moving a page must not lose.
    for (n, kid) in kids.iter().enumerate() {
        let page = doc.get_dictionary_mut(kid.as_reference().unwrap()).unwrap();
        page.set(
            "MediaBox",
            vec![0.into(), 0.into(), (101 + n as i64).into(), 200.into()],
        );
    }
    doc.objects.insert(
        root,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Count" => pages, "Kids" => kids,
            "Resources" => shared },
        ),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    let info = doc.add_object(dictionary! { "Author" => Object::string_literal("SecretAuthor") });
    doc.trailer.set("Root", catalog);
    doc.trailer.set("Info", info);
    doc.save(path).unwrap();
}

fn widths(path: &Path) -> Vec<i64> {
    let doc = Document::load(path).unwrap();
    doc.get_pages()
        .into_values()
        .map(|id| {
            let page = doc.get_dictionary(id).unwrap();
            let media = page.get(b"MediaBox").unwrap().as_array().unwrap();
            media[2].as_i64().unwrap()
        })
        .collect()
}

/// Which of the numbered pictures are still anywhere in the file.
fn pictures(path: &Path) -> Vec<i64> {
    let doc = Document::load(path).unwrap();
    let mut found: Vec<i64> = doc
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok()?.dict.get(b"Marker").ok()?.as_i64().ok())
        .collect();
    found.sort_unstable();
    found
}

#[test]
fn pdf_pages_can_be_kept_reordered_split_and_joined() {
    let dir = workdir("pdf-pages");
    let input = dir.join("doc.pdf");
    numbered_pdf(&input, 4, 40);
    let job = |pages: &str| pages::PageJob::Pages {
        path: input.clone(),
        pages: pages.into(),
    };

    let (made, _) = pages::run(&job("3, 1-2"), None, true).unwrap();
    assert_eq!(widths(&made[0]), [103, 101, 102]);
    // The deleted page's picture must really be gone.
    assert_eq!(pictures(&made[0]), [1, 2, 3]);
    assert!(pdf::inspect(&made[0]).unwrap().tags.is_empty());

    let (made, _) = pages::run(&job("2,2"), None, false).unwrap();
    assert_eq!(widths(&made[0]), [102, 102]);

    let split = pages::PageJob::Split {
        path: input.clone(),
        every: 3,
    };
    let (parts, _) = pages::run(&split, None, true).unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(widths(&parts[0]), [101, 102, 103]);
    assert_eq!(widths(&parts[1]), [104]);
    assert_eq!(pictures(&parts[1]), [4]);

    let merge = pages::PageJob::Merge {
        paths: vec![parts[1].clone(), parts[0].clone()],
    };
    let (joined, _) = pages::run(&merge, None, true).unwrap();
    assert_eq!(widths(&joined[0]), [104, 101, 102, 103]);
    assert_eq!(pictures(&joined[0]), [1, 2, 3, 4]);

    for bad in ["0", "5", "x", "", "1-9"] {
        assert!(pages::run(&job(bad), None, true).is_err(), "{bad:?}");
    }
    let too_big = pages::PageJob::Split {
        path: input.clone(),
        every: 4,
    };
    assert!(pages::run(&too_big, None, true).is_err());
}

#[test]
fn pdfs_are_brought_under_the_size_limit() {
    let dir = workdir("pdf-limit");
    let input = dir.join("scan.pdf");
    numbered_pdf(&input, 3, 700);
    let before = fs::metadata(&input).unwrap().len();
    let cap = video::target_bytes(0.2).unwrap();
    assert!(before > cap);
    let opts = TrimOptions {
        target_mb: 0.2,
        ..options()
    };
    let (out, note) = pdf::process(&input, &opts).unwrap();
    assert!(fs::metadata(&out).unwrap().len() <= cap, "{note:?}");
    assert_eq!(widths(&out).len(), 3);

    let hopeless = TrimOptions {
        target_mb: 0.001,
        ..options()
    };
    let (_, note) = pdf::process(&input, &hopeless).unwrap();
    assert_eq!(note.as_deref(), Some("Could not get under the size limit"));
}

#[tokio::test]
async fn hidden_details_are_shown_and_then_gone() {
    let dir = workdir("hidden");
    let no_tools = String::new();
    let photo_in = dir.join("photo.jpg");
    tagged_jpeg(&photo_in);
    let pdf_in = dir.join("doc.pdf");
    numbered_pdf(&pdf_in, 1, 40);

    let read = |path: PathBuf| {
        let kind = probe::kind_of(&path).unwrap();
        let no_tools = no_tools.clone();
        async move { hidden::read(&path, kind, Err(&no_tools)).await.unwrap() }
    };
    let found = read(photo_in.clone()).await;
    let value = |label: &str| {
        found
            .iter()
            .find(|d| d.label == label)
            .map(|d| d.value.clone())
    };
    assert_eq!(value("Camera make").as_deref(), Some("SecretCam"));
    let (cleaned, _) = photo::process(&photo_in, &options()).unwrap();
    assert!(read(cleaned).await.is_empty());

    let found = read(pdf_in.clone()).await;
    assert!(found
        .iter()
        .any(|d| d.label == "Author" && d.value == "SecretAuthor"));
    let (cleaned, _) = pdf::process(&pdf_in, &options()).unwrap();
    assert!(read(cleaned).await.is_empty());

    let tags = serde_json::json!({
        "format": { "tags": { "major_brand": "isom", "encoder": "Lavf", "title": "Trip",
            "location": "+51.5-000.1/" } },
        "streams": [{ "tags": { "handler_name": "VideoHandler" } }]
    });
    let found = hidden::media_details(&tags);
    assert_eq!(found[0].label, "location");
    assert_eq!(found.len(), 2, "{found:?}");
}
