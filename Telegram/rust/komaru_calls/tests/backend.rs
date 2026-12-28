use komaru_calls::{Backend, Call, End, MediaEvent, Update};
use std::sync::mpsc::{self, Sender};

#[derive(Default)]
struct TestBackend {
    peer: Option<Sender<Vec<u8>>>,
    camera: bool,
    muted: bool,
}

impl Backend for TestBackend {
    type Config = Sender<Vec<u8>>;
    type Error = &'static str;

    fn connect(
        &mut self,
        id: i64,
        outgoing: bool,
        camera: bool,
        peer: Self::Config,
    ) -> Result<(), Self::Error> {
        assert_eq!(id, 123);
        assert!(outgoing);
        self.camera = camera;
        self.peer = Some(peer);
        Ok(())
    }

    fn receive(&mut self, packet: &[u8]) -> Result<(), Self::Error> {
        self.peer
            .as_ref()
            .ok_or("early packet")?
            .send(packet.to_vec())
            .map_err(|_| "closed")
    }

    fn set_muted(&mut self, muted: bool) -> Result<(), Self::Error> {
        self.muted = muted;
        Ok(())
    }

    fn set_camera(&mut self, enabled: bool) -> Result<(), Self::Error> {
        self.camera = enabled;
        Ok(())
    }
}

#[test]
fn independent_backend_gets_only_the_selected_call() {
    let (peer, packets) = mpsc::channel();
    let mut backend = TestBackend::default();
    let mut call = Call::outgoing(42, true);
    assert!(call.prepared());
    call.update(111, Update::Signal(vec![])).unwrap();
    call.update(111, Update::Signal(vec![3])).unwrap();
    call.update(123, Update::Signal(vec![1, 2])).unwrap();
    call.update(
        123,
        Update::Ready {
            config: peer,
            verification: String::new(),
        },
    )
    .unwrap();
    call.bind(123).unwrap();
    for command in call.take_commands() {
        backend.execute(command).unwrap();
    }
    assert!(backend.camera);
    assert_eq!(packets.try_recv().unwrap(), [1, 2]);
    assert!(packets.try_recv().is_err());
    call.media(MediaEvent::Connected).unwrap();
    call.toggle_mute();
    call.toggle_camera();
    for command in call.take_commands() {
        backend.execute(command).unwrap();
    }
    assert!(backend.muted && !backend.camera);
    call.update(123, Update::Signal(vec![4])).unwrap();
    assert_eq!(
        call.update(123, Update::End(End::Finished)),
        Err(End::Finished)
    );
    assert!(call.take_commands().is_empty());
}
