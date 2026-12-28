use super::*;

fn ready() -> Update<()> {
    Update::Ready {
        config: (),
        verification: "🌊".into(),
    }
}

#[test]
fn outgoing_orders_signaling_after_transport_setup() {
    let mut call = Call::outgoing(4, false);
    assert!(call.prepared());
    assert!(!call.prepared());
    call.update(8, Update::End(End::Finished)).unwrap();
    call.update(7, Update::Signal(vec![42])).unwrap();
    call.update(7, ready()).unwrap();
    assert!(call.take_commands().is_empty());
    call.bind(7).unwrap();
    call.update(7, ready()).unwrap();
    call.update(7, Update::Ringing).unwrap();
    assert_eq!(call.state().phase, Phase::Connecting);
    assert!(matches!(call.take_commands().as_slice(),
        [Command::Connect{id:7,outgoing:true,video:false,..},Command::Signal(d)] if d==&[42]));
}

#[test]
fn bounded_early_signals_survive_drain_and_terminate_on_overflow() {
    let mut call = Call::<()>::incoming(1, 7, false, false).unwrap();
    for _ in 0..MAX_BUFFERED_BYTES / MAX_PACKET {
        call.update(7, Update::Signal(vec![0; MAX_PACKET])).unwrap();
        assert!(call.take_commands().is_empty());
    }
    assert_eq!(
        call.update(7, Update::Signal(vec![1])),
        Err(End::Overloaded)
    );
    assert_eq!(call.state().phase, Phase::Ended);
    assert!(!call.prepared());
    assert!(call.take_commands().is_empty());
}

#[test]
fn timed_out_call_cannot_attach_to_a_later_attempt() {
    let mut call = Call::<()>::outgoing(15, true);
    let next = Call::<()>::outgoing(15, true);
    assert_ne!(call.state().ticket, next.state().ticket);
    assert!(call.timed_out(Instant::now() + SETUP_TIMEOUT));
    call.prepared();
    assert_eq!(call.bind(0), Err(End::Failed));
    call.update(4, ready()).unwrap();
    assert!(call.take_commands().is_empty());
}

#[test]
fn camera_and_mute_wait_for_confirmation() {
    let mut call = Call::incoming(1, 7, true, false).unwrap();
    call.toggle_camera();
    assert!(call.take_commands().is_empty());
    call.prepared();
    call.update(7, ready()).unwrap();
    assert!(matches!(
        call.take_commands().as_slice(),
        [Command::Connect { video: false, .. }]
    ));
    call.media(MediaEvent::Connected).unwrap();
    for _ in 0..3 {
        call.toggle_mute();
        call.toggle_camera();
    }
    assert!(matches!(
        call.take_commands().as_slice(),
        [Command::Mute(true), Command::Camera(true)]
    ));
    assert!(call.media(MediaEvent::Camera(false)).is_err());
    call.media(MediaEvent::Muted(true)).unwrap();
    assert!(call.state().muted && !call.state().camera);
    call.toggle_camera();
    assert!(matches!(
        call.take_commands().as_slice(),
        [Command::Camera(true)]
    ));
}

#[test]
fn audio_call_never_requests_a_camera() {
    let mut call = Call::incoming(1, 7, false, true).unwrap();
    call.prepared();
    call.update(7, ready()).unwrap();
    call.media(MediaEvent::Connected).unwrap();
    call.toggle_camera();
    assert!(matches!(
        call.take_commands().as_slice(),
        [Command::Connect { video: false, .. }]
    ));
}

#[test]
fn frame_queue_discards_old_frames_and_invalid_data() {
    let (mut tx, rx) = video::channel();
    let now = Instant::now();
    for (w, h, r, len) in [
        (0, 2, 0, 0),
        (2, 2, 1, 5),
        (3, 3, 0, 16),
        (2, 2, 4, 6),
        (4096, 4096, 0, 6),
    ] {
        assert!(!tx.submit(w, h, r, &vec![0; len], now));
    }
    assert!(tx.submit(2, 2, 0, &[16; 6], now));
    assert!(!tx.submit(2, 2, 0, &[64; 6], now));
    assert!(tx.submit(
        3,
        1,
        1,
        &[16, 235, 16, 128, 128, 128, 128],
        now + Duration::from_secs(1)
    ));
    let picture = rx.recv().unwrap().convert();
    assert_eq!((picture.width, picture.height), (1, 3));
    assert_eq!(
        picture.pixels,
        [0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255]
    );
    assert!(rx.try_recv().is_none());
    drop(tx);
    assert!(rx.recv().is_none());
}
