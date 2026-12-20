use riotdroid::grpc::*;

#[test]
fn rgba_conversion() {
    let mut out = [0u32; 2];
    rgba_to_softbuffer(&[0x12, 0x34, 0x56, 0xFF, 0, 0, 0xFF, 0x80], &mut out);
    assert_eq!(out, [0x00123456, 0x000000FF]);
}

#[test]
fn rgba_short_buffer_converts_only_what_exists() {
    let mut out = [0xAAAAAAAAu32; 3];
    // 1 pixel complet + 2 octets de trop : seul le premier pixel est converti.
    rgba_to_softbuffer(&[1, 2, 3, 255, 9, 9], &mut out);
    assert_eq!(out, [0x00010203, 0xAAAAAAAA, 0xAAAAAAAA]);
}

#[test]
fn rgba_short_output_does_not_panic() {
    let mut out = [0u32; 1];
    rgba_to_softbuffer(&[1, 2, 3, 255, 4, 5, 6, 255], &mut out);
    assert_eq!(out, [0x00010203]);
}

#[test]
fn frame_from_parts_accepts_exact_size() {
    let f = frame_from_parts(2, 1, vec![0; 8]).unwrap();
    assert_eq!((f.width, f.height, f.rgba.len()), (2, 1, 8));
}

#[test]
fn frame_from_parts_rejects_wrong_size() {
    assert!(frame_from_parts(2, 2, vec![0; 8]).is_err());
    assert!(frame_from_parts(0, 0, vec![]).is_err());
}

#[test]
fn frame_from_parts_does_not_overflow() {
    assert!(frame_from_parts(u32::MAX, u32::MAX, vec![0; 4]).is_err());
}

#[test]
fn flip_rows_reverses_row_order() {
    let mut f = frame_from_parts(1, 2, vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    flip_rows(&mut f);
    assert_eq!(f.rgba, vec![5, 6, 7, 8, 1, 2, 3, 4]);
}

#[test]
fn flip_rows_odd_height_keeps_middle_row() {
    let mut f = frame_from_parts(1, 3, vec![1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3]).unwrap();
    flip_rows(&mut f);
    assert_eq!(f.rgba, vec![3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1]);
}

#[test]
#[ignore = "nécessite l'émulateur riotdroid démarré"]
fn live_screenshot() {
    use tokio_stream::StreamExt;
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let mut emu = Emu::connect(8554).await.unwrap();
        let mut frames = Box::pin(emu.frames(540).await.unwrap());
        let frame = frames.next().await.expect("flux terminé").unwrap();
        assert!(frame.width > 0);
        assert_eq!(frame.rgba.len(), (frame.width * frame.height * 4) as usize);
    });
}

#[test]
fn max_frame_bytes_fits_native_qhd_frame() {
    let needed = 1440 * 3200 * 4;
    assert!(MAX_FRAME_BYTES >= needed, "{MAX_FRAME_BYTES} < {needed}");
}
