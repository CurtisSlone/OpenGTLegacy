use super::*;

fn name(s: &str) -> Vec<u8> {
    let mut b = (s.len() as u16).to_le_bytes().to_vec();
    b.extend(s.as_bytes());
    b
}
fn ins(op: u8, operands: &[u8]) -> Vec<u8> {
    let mut b = 1u32.to_le_bytes().to_vec();
    b.push(op);
    b.extend(operands);
    b
}
fn path(s: &str) -> Vec<u8> {
    let mut b = 1u32.to_le_bytes().to_vec();
    b.extend(name(s));
    b
}
fn var(s: &str) -> Vec<u8> {
    let mut b = path(s);
    b.extend(0u32.to_le_bytes());
    ins(36, &b)
}
fn file(ops: &[Vec<u8>]) -> Vec<u8> {
    let mut b = b"ADCH005\0".to_vec();
    b.extend(name("t.ad"));
    for v in [0u32, 0, 0, ops.len() as u32] {
        b.extend(v.to_le_bytes());
    }
    b.extend(ops.concat());
    b
}

/// `module M { list = ["Hall", EventInfo("a_0000")]; list.push(3); }`
#[test]
fn reads_a_list_with_a_call_and_a_push() {
    let d = file(&[
        ins(21, &path("M")),
        var("list"),
        ins(29, &name("Hall")),
        var("EventInfo"),
        ins(29, &name("a_0000")),
        ins(6, &1u32.to_le_bytes()),
        ins(0, &2u32.to_le_bytes()),
        ins(1, &[]),
        ins(24, &[]),
        var("list"),
        ins(3, &name("push")),
        ins(12, &3u32.to_le_bytes()),
        ins(6, &1u32.to_le_bytes()),
        ins(24, &[]),
        ins(27, &[0]),
    ]);
    let c = constants(&d).expect("reads");
    assert_eq!(
        c["M.list"],
        Const::List(vec![
            Const::Text("Hall".into()),
            Const::Call("EventInfo".into(), vec![Const::Text("a_0000".into())]),
            Const::Int(3)
        ])
    );
    assert!(constants(&d[..d.len() - 1]).is_err());
    assert!(constants(b"ADCH004\0").is_err());
}
