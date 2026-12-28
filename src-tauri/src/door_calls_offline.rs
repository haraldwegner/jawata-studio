#[cfg(all(test, not(windows)))]
mod offline {
    use crate::door_calls::contract_tests::{normalised, through_door, through_invoke, world, UNSAFE};
    use crate::door_calls::DOOR_CALL_NAMES;
    use serde_json::json;
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::time::Duration;

    /// Panics when the address answers a TCP connect within two seconds. The network-less row door-net-test-locked
    /// is the only place the offline call may run: a plain namespace reaches the network here and stops at this check.
    fn refuse_when_a_network_answers(address: SocketAddr) {
        if TcpStream::connect_timeout(&address, Duration::from_secs(2)).is_ok() {
            panic!("door-net-test-locked: {address} answered; this test runs only in the network-less row door-net-test-locked");
        }
    }

    #[test]
    fn door_offline_download_or_update_jawata_answers_equal_through_invoke_and_the_door() {
        refuse_when_a_network_answers("1.1.1.1:443".parse().expect("an address"));
        assert_eq!(UNSAFE, ["downloadOrUpdateJawata", "javaStatus", "languageVerticals"]);
        assert_eq!(DOOR_CALL_NAMES.len(), 44);

        let call = "downloadOrUpdateJawata";
        let body = json!({});
        let invoke_world = world("offline-invoke", false);
        let door_world = world("offline-door", false);
        let via_invoke = normalised(call, through_invoke(&invoke_world, call, body.clone()), &invoke_world);
        let via_door = normalised(call, through_door(&door_world, call, &body), &door_world);

        let invoke_text = match &via_invoke {
            Err(text) if !text.is_empty() => text.clone(),
            other => panic!("through invoke, the offline call must answer a non-empty Err, got {other:?}"),
        };
        let door_text = match &via_door {
            Err(text) if !text.is_empty() => text.clone(),
            other => panic!("through the door, the offline call must answer a non-empty Err, got {other:?}"),
        };
        assert_eq!(
            via_invoke, via_door,
            "the two transports must answer equal: invoke answered {invoke_text:?}, the door answered {door_text:?}"
        );
    }

    #[test]
    #[should_panic(expected = "door-net-test-locked")]
    fn door_offline_check_refuses_when_a_network_answers() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        let address = listener.local_addr().expect("its address");
        refuse_when_a_network_answers(address);
    }
}
