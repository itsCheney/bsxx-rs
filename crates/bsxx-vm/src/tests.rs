use super::*;

/// Builds a script: code, labels (name, code offset) and string constants.
fn script(code: &[u8], labels: &[(&str, u32)], strings: &[&str]) -> Script {
    let mut out = vec![0u8; 0xA8];
    out[..16].copy_from_slice(b"BSXScript 3.3\0\0\0");
    let set = |out: &mut Vec<u8>, at: usize, v: usize| {
        out[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes())
    };
    set(&mut out, 0x10, 16); // stack slots
    set(&mut out, 0x14, 3); // registers
    set(&mut out, 0x1C, 2); // @ variables
    set(&mut out, 0x20, 4); // # variables
    let code_at = out.len();
    out.extend_from_slice(code);
    set(&mut out, 0x2C, code_at);
    set(&mut out, 0x30, code.len());
    let utf16z = |s: &str| -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(|u| u.to_le_bytes())
            .collect()
    };
    // Labels: (code offset, name offset) and a name block.
    let mut list = Vec::new();
    let mut block = Vec::new();
    for (name, at) in labels {
        list.extend_from_slice(&at.to_le_bytes());
        list.extend_from_slice(&((block.len() / 2) as u32).to_le_bytes());
        block.extend_from_slice(&utf16z(name));
    }
    let table = |out: &mut Vec<u8>, n: usize, list: &[u8], block: &[u8]| {
        let hdr = 0x38 + 0x10 * n;
        let at = out.len();
        set(out, hdr, at);
        set(out, hdr + 4, list.len());
        out.extend_from_slice(list);
        let at = out.len();
        set(out, hdr + 8, at);
        set(out, hdr + 12, block.len());
        out.extend_from_slice(block);
    };
    table(&mut out, 0, &list, &block);
    let mut list = Vec::new();
    let mut block = Vec::new();
    for s in strings {
        list.extend_from_slice(&((block.len() / 2) as u32).to_le_bytes());
        block.extend_from_slice(&utf16z(s));
    }
    table(&mut out, 1, &list, &block);
    for n in 2..7 {
        let at = out.len();
        set(&mut out, 0x38 + 0x10 * n, at);
        set(&mut out, 0x38 + 0x10 * n + 8, at);
    }
    Script::parse(out).unwrap()
}

fn op(kind: u16, value: i32) -> Vec<u8> {
    let mut v = kind.to_le_bytes().to_vec();
    v.extend_from_slice(&value.to_le_bytes());
    v
}

/// An 18-byte instruction: opcode, pad, result register, two operands.
fn ins3(opcode: u8, r: i32, a: (u16, i32), b: (u16, i32)) -> Vec<u8> {
    let mut v = vec![opcode, 0];
    v.extend_from_slice(&r.to_le_bytes());
    v.extend(op(a.0, a.1));
    v.extend(op(b.0, b.1));
    v
}

fn jump(opcode: u8, target: u32) -> Vec<u8> {
    let mut v = vec![opcode];
    v.extend_from_slice(&target.to_le_bytes());
    v
}

#[test]
fn moves_arithmetic_and_engine_args() {
    let mut code = Vec::new();
    code.extend(jump(0x38, 0)); // label boot
    code.extend(ins3(0x12, 0, (kind::VARIABLE, 1), (kind::INT, 7)));
    code.extend(ins3(0x16, 1, (kind::VARIABLE, 1), (kind::INT, 10))); // r1 = 7 - 10
    code.extend(ins3(0x12, 0, (kind::STACK, 1), (kind::STRING, 1)));
    code.extend(ins3(0x12, 0, (kind::STACK, 2), (kind::REGISTER, 1)));
    code.push(0x1E);
    let mut vm = Vm::new(script(&code, &[("boot", 0)], &["a", "bg01"])).unwrap();
    assert_eq!(vm.fetch().unwrap(), Fetched::Label(0));
    let f = vm.fetch().unwrap();
    assert_eq!(
        f,
        Fetched::Engine {
            opcode: 0x1E,
            operands: vec![]
        }
    );
    assert_eq!(vm.variables[1], 7);
    assert_eq!(vm.arg_str(1).unwrap().as_deref(), Some("bg01"));
    assert_eq!(vm.arg(2).unwrap(), -3);
    assert_eq!(vm.registers[0], -3);
}

#[test]
fn compare_order_and_branches() {
    // r0 = 5 > 3; jump-if-false over a message; then 3 > 5; jump-if-false.
    let mut code = Vec::new();
    code.extend(ins3(0x0C, 0, (kind::INT, 5), (kind::INT, 3)));
    let skip1 = code.len() + 5 + 6;
    code.extend(jump(0x06, skip1 as u32));
    code.extend([0x1D, 0, 0, 0, 0, 0]); // message 0, reached
    code.extend(ins3(0x0C, 0, (kind::INT, 3), (kind::INT, 5)));
    let skip2 = code.len() + 5 + 6;
    code.extend(jump(0x06, skip2 as u32));
    code.extend([0x1D, 0, 1, 0, 0, 0]); // message 1, skipped
    code.extend([0x1D, 0, 2, 0, 0, 0]); // message 2
    let mut vm = Vm::new(script(&code, &[("boot", 0)], &[])).unwrap();
    vm.tracing = true;
    let msgs: Vec<u32> = (0..2)
        .map(|_| match vm.fetch().unwrap() {
            Fetched::Message(m) => m.message,
            f => panic!("{f:?}"),
        })
        .collect();
    assert_eq!(msgs, [0, 2]);
    let taken: Vec<bool> = vm
        .flow
        .iter()
        .map(|f| match f {
            Flow::Branch { taken, .. } => *taken,
            _ => panic!(),
        })
        .collect();
    assert_eq!(taken, [false, true]);
}

#[test]
fn call_and_return() {
    // boot: call sub; engine 0x2E; sub: inc #0; return.
    let mut code = Vec::new();
    code.extend(jump(0x09, 1));
    code.push(0x2E);
    let sub = code.len() as u32;
    code.extend(jump(0x38, 1));
    let mut inc = vec![0x1B, 0];
    inc.extend_from_slice(&2i32.to_le_bytes());
    inc.extend(op(kind::VARIABLE, 0));
    code.extend(inc);
    code.push(0x0A);
    let mut vm = Vm::new(script(&code, &[("boot", 0), ("sub", sub)], &[])).unwrap();
    vm.label = 0;
    assert_eq!(vm.fetch().unwrap(), Fetched::Label(1));
    assert_eq!(vm.sp, 2);
    assert_eq!(
        vm.fetch().unwrap(),
        Fetched::Engine {
            opcode: 0x2E,
            operands: vec![]
        }
    );
    assert_eq!(
        (vm.sp, vm.label, vm.variables[0], vm.registers[2]),
        (0, 0, 1, 1)
    );
}

#[test]
fn choices_resolve_labels() {
    let mut code = Vec::new();
    code.extend(ins3(0x12, 0, (kind::STACK, 1), (kind::INT, 0)));
    code.extend(ins3(0x12, 0, (kind::STACK, 2), (kind::INT, 9)));
    code.push(0x33);
    code.extend_from_slice(&4i32.to_le_bytes());
    code.extend_from_slice(&1i32.to_le_bytes());
    code.extend_from_slice(&77i32.to_le_bytes());
    code.extend(jump(0x34, u32::MAX));
    let target = code.len() as u32;
    code.push(0x0A);
    let mut vm = Vm::new(script(&code, &[("boot", 0), ("there", target)], &[])).unwrap();
    assert!(matches!(
        vm.fetch().unwrap(),
        Fetched::Engine { opcode: 0x34, .. }
    ));
    assert_eq!(vm.select_operand, -1);
    assert_eq!(
        vm.choices,
        [Choice {
            id: 4,
            kind: 0,
            value: 9,
            target: target as i32,
            extra: 77
        }]
    );
}

#[test]
fn errors_stop_the_run() {
    let code = ins3(0x18, 0, (kind::INT, 1), (kind::INT, 0));
    let mut vm = Vm::new(script(&code, &[("boot", 0)], &[])).unwrap();
    assert_eq!(vm.fetch(), Err(Error::DivideByZero { pc: 0 }));
    let code = ins3(0x15, 0, (kind::STRING, 1), (kind::INT, 0));
    let mut vm = Vm::new(script(&code, &[("boot", 0)], &[])).unwrap();
    assert!(matches!(vm.fetch(), Err(Error::BadOperand { .. })));
    let mut vm = Vm::new(script(&[0x0A], &[("boot", 0)], &[])).unwrap();
    assert!(matches!(vm.fetch(), Err(Error::StackUnderflow { .. })));
    assert!(Vm::new(script(&[0x0A], &[("start", 0)], &[])).is_err());
}

#[test]
fn reset_keeps_globals() {
    let mut code = Vec::new();
    code.extend(ins3(0x12, 0, (kind::GLOBAL, 0), (kind::INT, 3)));
    code.extend(ins3(0x12, 0, (kind::VARIABLE, 0), (kind::INT, 4)));
    code.push(0x00);
    let mut vm = Vm::new(script(&code, &[("boot", 0)], &[])).unwrap();
    assert_eq!(vm.fetch().unwrap(), Fetched::Reset);
    assert_eq!((vm.globals[0], vm.variables[0], vm.pc), (3, 0, 0));
}
