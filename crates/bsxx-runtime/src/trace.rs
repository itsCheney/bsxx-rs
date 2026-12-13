//! Trace calls for what the VM hands back to the engine.

use bsxx_trace::{Arg, Call};
use bsxx_vm::opcodes::{self, Arg as K};
use bsxx_vm::{Fetched, Vm};

/// The arguments of an engine opcode as trace values.
pub fn trace_args(vm: &Vm, args: &[K]) -> Vec<Arg> {
    args.iter()
        .enumerate()
        .map(|(i, a)| {
            let v = vm.arg(i + 1).unwrap_or(0);
            match a {
                K::Int => Arg::Int(v.into()),
                K::StrOrStop if v < 0 => Arg::Int(v.into()),
                K::Str | K::StrOrStop => match vm.string(v) {
                    Some(s) => Arg::Str(s),
                    None => Arg::Int(v.into()),
                },
            }
        })
        .collect()
}

/// The trace call for something the VM handed back, after the fetch.
pub fn trace_call(vm: &Vm, f: &Fetched) -> Call {
    let mut c = match f {
        Fetched::Reset => Call::new("reset", vec![]),
        Fetched::Quit => Call::new("quit", vec![]),
        Fetched::Close => Call::new("close", vec![]),
        Fetched::Label(n) => Call::new("label", vec![Arg::Int((*n).into())]),
        Fetched::Message(m) => {
            let sc = vm.script();
            let mut args = vec![match sc.message(m.message as usize) {
                Ok(t) => Arg::Str(t),
                Err(_) => Arg::Int(m.message.into()),
            }];
            if m.kind >= 1 {
                args.push(match usize::try_from(m.name).ok().map(|n| sc.name(n)) {
                    Some(Ok(n)) => Arg::Str(n),
                    _ => Arg::Int(m.name.into()),
                });
            }
            Call::new("message", args)
        }
        Fetched::Engine { opcode, .. } => match opcodes::engine_opcode(*opcode) {
            Some((name, args)) => Call::new(name, trace_args(vm, args)),
            None => Call::new(&format!("op.{opcode}"), vec![]),
        },
    };
    c.pc = Some(vm.pc as u64);
    c
}
