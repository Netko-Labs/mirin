use super::*;

#[test]
fn a_refused_import_does_not_report_a_frame_or_end_letterboxing() {
    let (sender, events) = std::sync::mpsc::sync_channel(4);
    let cast = Cast {
        pid: 1,
        width: 1,
        height: 1,
        token: [7; 16],
        sender,
    };
    let mut receiver = Receiver {
        port: MACH_PORT_NULL,
        last: Status::Ready,
    };
    assert!(receiver.accept(&cast, true, None).is_none());
    assert!(events.try_recv().is_err());
    assert!(receiver.accept(&cast, false, None).is_none());
    assert_eq!(&events.try_recv().unwrap()[4..8], &2u32.to_le_bytes());
    assert!(receiver.accept(&cast, true, None).is_none());
    assert!(receiver.accept(&cast, false, None).is_none());
    assert!(receiver.last == Status::Letterboxed);
    assert!(events.try_recv().is_err());
}

#[test]
fn a_cast_requires_a_pid_bounded_dimensions_and_a_complete_token() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let parse = |data: &[u8]| Cast::parse(data, sender.clone());
    let request = |pid: u32, width: u32, height: u32| {
        let mut data = [pid, width, height].map(u32::to_le_bytes).concat();
        data.extend([42; 16]);
        data
    };
    let mut data = request(21, 8192, 2048);
    let cast = parse(&data).unwrap();
    cast.status(Status::Ready);
    let status = receiver.recv().unwrap();
    assert_eq!(&status[..4], &STATUS.to_le_bytes());
    assert_eq!(&status[4..8], &1u32.to_le_bytes());
    assert_eq!(&status[8..], &[42; 16]);
    for length in 0..data.len() {
        assert!(parse(&data[..length]).is_none());
    }
    data.push(42);
    assert!(parse(&data).is_none());
    for (pid, width, height) in [
        (0, 1, 1),
        (u32::MAX, 1, 1),
        (21, 0, 1),
        (21, 1, 8193),
        (21, 8192, 2049),
    ] {
        assert!(parse(&request(pid, width, height)).is_none());
    }
}

#[test]
fn a_frame_requires_a_kernel_audit_trailer_and_both_port_rights() {
    let mut msg = Message::default();
    msg.header.msgh_size = MESSAGE_SIZE as u32;
    msg.header.msgh_id = MESSAGE_ID;
    msg.header.msgh_bits = MACH_MSGH_BITS_COMPLEX | MACH_MSG_TYPE_MOVE_SEND_ONCE;
    msg.header.msgh_remote_port = 6;
    msg.body.msgh_descriptor_count = 1;
    msg.surface = mach_msg_port_descriptor_t::new(7, MACH_MSG_TYPE_MOVE_SEND);
    msg.trailer.msgh_trailer_size = size_of::<mach_msg_audit_trailer_t>() as u32;
    msg.trailer.msgh_audit.val[5] = 123;
    assert!(msg.valid(123));
    assert!(!msg.valid(124));
    msg.header.msgh_id = LETTERBOXED;
    assert!(msg.valid(123));
    msg.trailer.msgh_trailer_size -= 1;
    assert!(!msg.valid(123));
    msg.trailer.msgh_trailer_size += 1;
    msg.header.msgh_size -= 4;
    assert!(!msg.valid(123));
    msg.header.msgh_size += 4;
    msg.surface.disposition = MACH_MSG_TYPE_MOVE_RECEIVE as u8;
    assert!(!msg.valid(123));
    msg.surface.disposition = MACH_MSG_TYPE_MOVE_SEND as u8;
    msg.header.msgh_remote_port = MACH_PORT_NULL;
    assert!(!msg.valid(123));
    msg.header.msgh_remote_port = 6;
    msg.header.msgh_bits = MACH_MSGH_BITS_COMPLEX | MACH_MSG_TYPE_MOVE_SEND;
    assert!(!msg.valid(123));
}
