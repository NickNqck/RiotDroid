//! Écran de chargement : dessin et rythme, sans fenêtre.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::{Duration, Instant};

use riotdroid::loader::{fade, Loader, Pace, Step};

/// Compte les allocations du fil en cours, pour vérifier qu'une image n'en fait aucune.
struct Counter;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static COUNTER: Counter = Counter;

const BACKGROUND: u32 = 0x0014_1415;

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn image(
    loader: &mut Loader,
    w: u32,
    h: u32,
    scale: f32,
    now: Instant,
    animated: bool,
) -> Vec<u32> {
    let mut pixels = vec![0u32; (w * h) as usize];
    loader.draw(&mut pixels, w, h, scale, now, animated);
    pixels
}

/// Seuls le texte et le téléphone au trait montent le rouge : le fond et le vert non.
fn light(pixel: u32) -> bool {
    (pixel >> 16) & 0xFF > 0x30
}

#[test]
fn steps_have_the_spec_texts_and_thirds() {
    assert_eq!(Step::Android(None).text(), "Démarrage d'Android");
    assert_eq!(Step::Account("Test".into()).text(), "Ouverture du compte");
    assert_eq!(Step::App.text(), "Lancement de Riot Mobile");
    assert_eq!(Step::Android(None).progress(), 1.0 / 3.0);
    assert_eq!(Step::Account("Test".into()).progress(), 2.0 / 3.0);
    assert_eq!(Step::App.progress(), 1.0);
}

#[test]
fn image_depends_only_on_the_time_and_moves_only_when_animated() {
    let start = Instant::now();
    let later = start + ms(1000);
    let mut loader = Loader::new(start);
    let first = image(&mut loader, 459, 918, 1.0, later, true);
    assert_eq!(first, image(&mut loader, 459, 918, 1.0, later, true));
    assert_eq!(
        first,
        image(&mut Loader::new(start), 459, 918, 1.0, later, true)
    );
    assert_ne!(
        first,
        image(&mut loader, 459, 918, 1.0, later + ms(100), true)
    );

    let still = image(&mut loader, 459, 918, 1.0, later, false);
    assert_eq!(
        still,
        image(&mut loader, 459, 918, 1.0, later + ms(100), false)
    );
}

/// Colonne du premier pixel vert, à hauteur du cadre.
fn frame_left(pixels: &[u32], w: usize) -> usize {
    (0..w)
        .find(|x| {
            (0..500).any(|y| {
                let pixel = pixels[y * w + x];
                (pixel >> 8) & 0xFF > 0x90 && (pixel >> 16) & 0xFF < 0x30
            })
        })
        .unwrap()
}

#[test]
fn the_frame_tightens_at_each_step() {
    let start = Instant::now();
    let mut loader = Loader::new(start);
    let mut lefts = Vec::new();
    for step in [
        Step::Android(Some("Test".into())),
        Step::Account("Test".into()),
        Step::App,
    ] {
        loader.set_step(step, start);
        lefts.push(frame_left(
            &image(&mut loader, 459, 918, 1.0, start, false),
            459,
        ));
    }
    assert!(
        lefts[0] + 8 < lefts[1] && lefts[1] + 8 < lefts[2],
        "{lefts:?}"
    );
}

#[test]
fn a_long_step_keeps_moving_forward() {
    // Un démarrage à froid dure plus d'une minute : un écran figé ferait croire
    // à un plantage.
    let start = Instant::now();
    let mut loader = Loader::new(start);
    let green = |pixels: &[u32]| {
        pixels[459 * 550..]
            .iter()
            .filter(|&&p| (p >> 8) & 0xFF > 0x90 && (p >> 16) & 0xFF < 0x30)
            .count()
    };
    let mut seen = Vec::new();
    for seconds in [1, 10, 30, 60] {
        let now = start + ms(1000 * seconds);
        seen.push(green(&image(&mut loader, 459, 918, 1.0, now, true)));
    }
    assert!(seen.windows(2).all(|pair| pair[0] < pair[1]), "{seen:?}");
    // Sans jamais dépasser la part de l'étape.
    let still = green(&image(&mut loader, 459, 918, 1.0, start, false));
    assert!(seen[3] <= still, "{seen:?} {still}");
}

#[test]
fn nothing_is_drawn_around_the_frame() {
    let start = Instant::now();
    let mut loader = Loader::new(start);
    loader.set_step(Step::Account("Test".into()), start);
    for seconds in [0, 1, 7] {
        let pixels = image(&mut loader, 459, 918, 1.0, start + ms(1000 * seconds), true);
        for (index, &pixel) in pixels.iter().enumerate() {
            let (x, y) = (index % 459, index / 459);
            if !(80..379).contains(&x) || !(200..=700).contains(&y) {
                assert_eq!(pixel, BACKGROUND, "{x},{y}");
            }
        }
    }
}

#[test]
fn a_new_step_changes_a_still_image() {
    let start = Instant::now();
    let mut loader = Loader::new(start);
    let android = image(&mut loader, 459, 918, 1.0, start, false);
    loader.set_step(Step::App, start);
    assert_ne!(android, image(&mut loader, 459, 918, 1.0, start, false));
}

#[test]
fn any_size_and_long_names_stay_inside_the_window() {
    let start = Instant::now();
    for (w, h) in [
        (0, 0),
        (1, 1),
        (200, 80),
        (459, 918),
        (2000, 300),
        (320, 918),
    ] {
        for letter in ["Œ", "W"] {
            for scale in [1.0, 2.0] {
                let mut loader = Loader::new(start);
                loader.set_step(Step::Account(letter.repeat(32)), start);
                for animated in [false, true] {
                    let pixels = image(&mut loader, w, h, scale, start + ms(700), animated);
                    if w < 20 {
                        continue;
                    }
                    for (index, &pixel) in pixels.iter().enumerate() {
                        let (x, y) = (index as u32 % w, index as u32 / w);
                        let border = x < 4 || y < 4 || x >= w - 4 || y >= h - 4;
                        assert!(!(border && light(pixel)), "{w}×{h} {letter} : bord {x},{y}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_name_too_long_ends_with_an_ellipsis_and_stays_during_the_app_step() {
    let start = Instant::now();
    let mut loader = Loader::new(start);
    loader.set_step(Step::Account("W".repeat(32)), start);
    image(&mut loader, 459, 918, 1.0, start, false);
    let shown = loader.shown_name().unwrap().to_owned();
    assert!(shown.starts_with('W') && shown.ends_with('…'), "{shown}");
    assert!(shown.chars().count() < 32);

    loader.set_step(Step::App, start);
    image(&mut loader, 459, 918, 1.0, start, false);
    assert_eq!(loader.shown_name(), Some(shown.as_str()));

    loader.set_step(Step::Account("Test".into()), start);
    image(&mut loader, 459, 918, 1.0, start, false);
    assert_eq!(loader.shown_name(), Some("Test"));

    loader.set_step(Step::Android(None), start);
    image(&mut loader, 459, 918, 1.0, start, false);
    assert_eq!(loader.shown_name(), None);
}

#[test]
fn the_account_is_named_while_android_starts() {
    let start = Instant::now();
    let mut loader = Loader::new(start);
    loader.set_step(Step::Android(Some("Test".into())), start);
    image(&mut loader, 459, 918, 1.0, start, false);
    assert_eq!(loader.shown_name(), Some("Test"));
}

#[test]
fn text_is_drawn_under_the_phone() {
    let start = Instant::now();
    let mut loader = Loader::new(start);
    let pixels = image(&mut loader, 459, 918, 1.0, start, false);
    let lower = &pixels[459 * 550..];
    assert!(lower.iter().filter(|&&p| (p >> 16) & 0xFF > 0x60).count() > 100);
}

#[test]
fn top_left_corner_is_the_background() {
    let start = Instant::now();
    for (w, h) in [(459, 918), (2000, 300), (900, 1960), (600, 600)] {
        let pixels = image(&mut Loader::new(start), w, h, 1.0, start, false);
        assert_eq!(pixels[0], BACKGROUND, "{w}×{h}");
    }
}

#[test]
fn no_allocation_per_image_at_a_constant_size() {
    let start = Instant::now();
    let mut loader = Loader::new(start);
    loader.set_step(Step::Account("Test".into()), start);
    let mut pixels = vec![0u32; 459 * 918];
    loader.draw(&mut pixels, 459, 918, 1.0, start, true);
    let before = ALLOCATIONS.with(Cell::get);
    for frame in 1..60 {
        loader.draw(&mut pixels, 459, 918, 1.0, start + ms(16 * frame), true);
    }
    assert_eq!(ALLOCATIONS.with(Cell::get), before);
}

#[test]
fn fade_goes_from_the_first_image_to_the_second() {
    let from = [0x0000_00FFu32, 0x0010_80F0];
    let to = [0x00FF_0000u32, 0x0090_8010];
    let mix = |alpha| {
        let mut dst = to;
        fade(&from, &mut dst, alpha);
        dst
    };
    assert_eq!(mix(0), from);
    assert_eq!(mix(255), to);
    for (index, pixel) in mix(128).into_iter().enumerate() {
        for shift in [16, 8, 0] {
            let channel = |p: u32| ((p >> shift) & 0xFF) as i32;
            let middle = (channel(from[index]) + channel(to[index])) / 2;
            assert!((channel(pixel) - middle).abs() <= 1);
        }
    }
}

#[test]
fn pace_drops_to_thirty_images_and_comes_back_with_a_margin() {
    let mut pace = Pace::default();
    assert_eq!(pace.interval(), ms(16));
    pace.record(ms(40));
    assert_eq!(
        pace.interval(),
        ms(16),
        "une seule image lente ne compte pas"
    );

    let mut pace = Pace::default();
    for _ in 0..10 {
        pace.record(ms(9));
    }
    assert_eq!(pace.interval(), ms(33));
    for _ in 0..30 {
        pace.record(ms(6));
    }
    assert_eq!(pace.interval(), ms(33));
    for _ in 0..30 {
        pace.record(ms(3));
    }
    assert_eq!(pace.interval(), ms(16));
    for _ in 0..30 {
        pace.record(ms(6));
    }
    assert_eq!(pace.interval(), ms(16));
}

#[test]
#[ignore = "mesure : cargo test --release --test loader_test -- --ignored --nocapture"]
fn drawing_is_fast() {
    let start = Instant::now();
    let mut loader = Loader::new(start);
    loader.set_step(Step::Account("Test".into()), start);
    let mut pixels = vec![0u32; 900 * 1960];
    loader.draw(&mut pixels, 900, 1960, 2.0, start, true);
    let measured = Instant::now();
    for frame in 1..=200 {
        loader.draw(&mut pixels, 900, 1960, 2.0, start + ms(16 * frame), true);
        std::hint::black_box(&pixels);
    }
    let mean = measured.elapsed() / 200;
    println!("moyenne par image en 900×1960 : {mean:?}");
    assert!(mean < ms(6), "{mean:?}");
}

#[test]
#[ignore = "à regarder : RIOTDROID_IMAGES=<dossier> cargo test --test loader_test save_images -- --ignored"]
fn save_images() {
    let folder = std::path::PathBuf::from(std::env::var("RIOTDROID_IMAGES").unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    let start = Instant::now();
    let steps = [
        ("android", Step::Android(Some("Test".into()))),
        ("compte", Step::Account("Test".into())),
        ("appli", Step::App),
    ];
    let mut loader = Loader::new(start);
    for (index, (label, step)) in steps.into_iter().enumerate() {
        let begin = start + ms(3000 * index as u64);
        loader.set_step(step, begin);
        for after in [0, 500, 1000] {
            let pixels = image(&mut loader, 459, 918, 1.0, begin + ms(after), true);
            let name = format!("{label}-{after}ms.png");
            std::fs::write(folder.join(name), png(&pixels, 459, 918)).unwrap();
        }
    }
    loader.set_step(Step::Account("W".repeat(32)), start);
    let pixels = image(&mut loader, 459, 918, 1.0, start + ms(20_000), true);
    std::fs::write(folder.join("nom-long.png"), png(&pixels, 459, 918)).unwrap();
}

/// PNG sans compression : de quoi regarder une image, sans dépendance de plus.
fn png(pixels: &[u32], w: u32, h: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let body: Vec<u8> = kind.iter().chain(data).copied().collect();
        let mut crc = !0u32;
        for &byte in &body {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
            }
        }
        out.extend(body);
        out.extend((!crc).to_be_bytes());
    }

    let mut raw = Vec::new();
    for row in pixels.chunks(w as usize) {
        raw.push(0);
        for &pixel in row {
            raw.extend(&pixel.to_be_bytes()[1..]);
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks = raw.chunks(0xFFFF);
    let count = blocks.len();
    for (index, block) in blocks.enumerate() {
        zlib.push(u8::from(index + 1 == count));
        zlib.extend((block.len() as u16).to_le_bytes());
        zlib.extend((!(block.len() as u16)).to_le_bytes());
        zlib.extend(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend(((b << 16) | a).to_be_bytes());

    let mut header = Vec::new();
    header.extend(w.to_be_bytes());
    header.extend(h.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    out
}
