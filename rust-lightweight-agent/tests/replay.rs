use rust_lightweight_agent::replay::*;
#[test]
fn replay_gap() {
    let mut r = Replay::default();
    assert_eq!(r.accept(1, [1; 32]).unwrap(), Disposition::New);
    assert_eq!(r.accept(1, [1; 32]).unwrap(), Disposition::Duplicate);
    assert!(r.accept(1, [2; 32]).is_err());
    assert!(r.accept(3, [3; 32]).is_err());
    assert_eq!(r.through(), 1);
    assert!(r.accept(0, [0; 32]).is_err());
}
#[test]
fn pause_and_ack() {
    let mut q = Outbox::default();
    assert!(q.push(vec![1; 65537]).is_err());
    for i in 1..=32 {
        assert_eq!(q.push(vec![i; 65536]).unwrap(), u64::from(i));
    }
    assert!(q.push(vec![0]).is_err());
    assert!(q.ack(33).is_err());
    q.ack(2).unwrap();
    assert_eq!(q.pending().next().unwrap()[0], 3);
    q.ack(2).unwrap();
    assert_eq!(q.push(vec![1]).unwrap(), 33);
    q.ack(33).unwrap();
    assert_eq!(q.pending().count(), 0);
}
#[test]
fn bounded_transfer() {
    assert!(chunks("id", &vec![0; 4194305]).is_err());
    let data = vec![17; 4194304];
    let c: Vec<_> = chunks("id", &data).unwrap().collect();
    assert_eq!(c.len(), 128);
    let mut a = Assembly::default();
    assert!(a.add(&c[1]).is_err());
    for part in &c[..127] {
        assert!(a.add(part).unwrap().is_none());
    }
    let mut bad = c[127].clone();
    bad.sha256 = "0".repeat(64);
    assert!(a.add(&bad).is_err());
    assert_eq!(a.add(&c[127]).unwrap().unwrap(), data);
    let mut wrong = chunks("id", b"abc").unwrap().next().unwrap();
    wrong.data = "YmFk".into();
    assert!(a.add(&wrong).is_err());
}
