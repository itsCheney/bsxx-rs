//! The BSXScript virtual machine.
//!
//! The engine splits a script's opcodes in two. Arithmetic, moves, jumps,
//! calls and choice registration run inside the VM: [`Vm::fetch`] carries
//! them out one after another until it meets an opcode the engine itself
//! has to carry out (a message, a picture, a sound, a wait...). It then
//! hands that opcode back as a [`Fetched`] and the engine runs it; the
//! engine runs one such opcode per frame.
//!
//! State, as the engine keeps it:
//!
//! - registers (`r`), set by every arithmetic and move instruction;
//!   conditional jumps test `r0`;
//! - a stack of 4-byte slots with a stack pointer `sp`. Calls push the
//!   return address and the current label; arguments for engine opcodes are
//!   the slots `sp + 1`, `sp + 2`, ...;
//! - `@` variables, kept over a reset, and `#` variables, cleared by it;
//! - float variables (none in the scripts seen so far).
//!
//! Operands are a u16 kind and a u32 value, see [`Operand`]. Strings are
//! passed as indices into the script's string constants.
//!
//! The VM is deterministic: it has no clock and no random numbers.

pub mod opcodes;

use bsxx_format::script::{instruction_len, Script};
use std::collections::VecDeque;
use std::fmt;

/// What can go wrong running a script. The original engine shows a message
/// box for most of these; here they stop the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The program counter left the code.
    PcOutOfRange(i64),
    UnknownOpcode {
        pc: usize,
        opcode: u8,
    },
    /// An operand kind the instruction does not take.
    BadOperand {
        pc: usize,
        kind: u16,
    },
    /// A register, variable or stack slot past the end of its array.
    OutOfRange {
        pc: usize,
        what: &'static str,
        index: i64,
    },
    UnknownLabel(String),
    StackOverflow {
        pc: usize,
    },
    StackUnderflow {
        pc: usize,
    },
    DivideByZero {
        pc: usize,
    },
    /// Float variables: their conversion to integers is not read yet.
    FloatVariable {
        pc: usize,
    },
    Format(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::PcOutOfRange(pc) => write!(f, "pc {pc:#x} is outside the code"),
            Error::UnknownOpcode { pc, opcode } => {
                write!(f, "unknown opcode {opcode:#04x} at {pc:#x}")
            }
            Error::BadOperand { pc, kind } => {
                write!(
                    f,
                    "operand kind {kind:#x} not taken by the instruction at {pc:#x}"
                )
            }
            Error::OutOfRange { pc, what, index } => {
                write!(f, "{what} {index} out of range at {pc:#x}")
            }
            Error::UnknownLabel(l) => write!(f, "no label {l}"),
            Error::StackOverflow { pc } => write!(f, "stack overflow at {pc:#x}"),
            Error::StackUnderflow { pc } => write!(f, "return with an empty stack at {pc:#x}"),
            Error::DivideByZero { pc } => write!(f, "division by zero at {pc:#x}"),
            Error::FloatVariable { pc } => {
                write!(f, "float variable at {pc:#x}: not supported yet")
            }
            Error::Format(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Operand kinds.
pub mod kind {
    /// Integer given in the instruction.
    pub const INT: u16 = 0x100;
    /// String constant index given in the instruction.
    pub const STRING: u16 = 0x101;
    /// `@` variable.
    pub const GLOBAL: u16 = 0x102;
    /// `#` variable.
    pub const VARIABLE: u16 = 0x103;
    /// Stack slot, counted from the stack pointer.
    pub const STACK: u16 = 0x104;
    pub const REGISTER: u16 = 0x105;
    pub const FLOAT: u16 = 0x106;
}

/// An operand: a kind (see [`kind`]) and a value or index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operand {
    pub kind: u16,
    pub value: i32,
}

/// A message opcode (0x1D).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// 0 text only, 1 with a name, 2 with a name and more names, 3 like 2
    /// with one more field.
    pub kind: u8,
    /// Index into the messages.
    pub message: u32,
    /// Index into the character names, or -1.
    pub name: i32,
    /// More indices into the character names (kinds 2 and 3); what the
    /// engine does with them is not read yet.
    pub names: Vec<u32>,
    /// The field kind 3 adds, or -1.
    pub extra: i32,
}

/// What [`Vm::fetch`] hands back to the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    /// 0x00: the VM was reset and stands at the label `boot`; the engine
    /// resets itself.
    Reset,
    /// 0x01: close the program.
    Quit,
    /// 0x02: close the program, the other way (not read yet). The pc stays
    /// on this instruction.
    Close,
    Message(Message),
    /// 0x38: the code reached label `n`. The engine fetches on at once.
    Label(u32),
    /// Any other engine opcode, with its inline operand bytes (most have
    /// none and take their arguments from the stack, see [`Vm::arg`]).
    Engine {
        opcode: u8,
        operands: Vec<u8>,
    },
}

/// A choice registered by opcode 0x33 for the next 0x34.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    /// First operand: the choice's number.
    pub id: i32,
    /// Argument 1: -2 keeps `target` as given, -1 takes the target from
    /// argument 2, 0 and up mean `target` is a label.
    pub kind: i32,
    /// Argument 2, or 0 when `kind` is -1.
    pub value: i32,
    /// Target: a code offset once labels are resolved.
    pub target: i32,
    /// Third operand (not read yet).
    pub extra: i32,
}

/// A control-flow event, kept when [`Vm::tracing`] is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// A conditional jump at `pc`: whether it jumped.
    Branch {
        pc: usize,
        taken: bool,
    },
    Call {
        pc: usize,
        label: u32,
    },
    Return {
        pc: usize,
        to: usize,
    },
}

/// Most messages whose position the VM remembers (the engine keeps 50).
const MESSAGE_RING: usize = 50;

pub struct Vm {
    script: Script,
    pub pc: usize,
    pub sp: usize,
    pub stack: Vec<i32>,
    pub registers: Vec<i32>,
    pub globals: Vec<i32>,
    pub variables: Vec<i32>,
    /// Label most recently reached, or -1.
    pub label: i32,
    /// Set by 0x07 and 0x08: a code offset and whether it came from 0x08.
    /// Cleared when the label mark at that offset is reached.
    pub pending: (u32, bool),
    /// Operand of the last 0x34.
    pub select_operand: i32,
    pub choices: Vec<Choice>,
    /// Code offsets of the last messages, oldest first.
    pub message_ring: VecDeque<usize>,
    /// Keep [`Flow`] events in [`Vm::flow`].
    pub tracing: bool,
    pub flow: Vec<Flow>,
}

impl Vm {
    /// A VM for `script`, standing at the label `boot`.
    pub fn new(script: Script) -> Result<Vm> {
        let mut vm = Vm {
            pc: 0,
            sp: 0,
            stack: vec![0; script.stack_size as usize],
            registers: vec![0; script.registers as usize],
            globals: vec![0; script.globals as usize],
            variables: vec![0; script.variables as usize],
            label: -1,
            pending: (0, false),
            select_operand: -1,
            choices: Vec::new(),
            message_ring: VecDeque::new(),
            tracing: false,
            flow: Vec::new(),
            script,
        };
        vm.reset()?;
        Ok(vm)
    }

    pub fn script(&self) -> &Script {
        &self.script
    }

    /// What opcode 0x00 does: clear the stack, `#` variables, choices and
    /// message ring, and go to the label `boot`.
    pub fn reset(&mut self) -> Result<()> {
        self.pc = 0;
        self.sp = 0;
        self.label = -1;
        self.pending = (0, false);
        self.variables.iter_mut().for_each(|v| *v = 0);
        self.message_ring.clear();
        self.choices.clear();
        self.jump_to_label("boot")
    }

    /// Goes to a label by its number in the label table.
    pub fn jump_to_label_index(&mut self, n: u32) -> Result<()> {
        self.pc = self.label_pc(n as i32)?;
        Ok(())
    }

    /// Goes to a label by name.
    pub fn jump_to_label(&mut self, name: &str) -> Result<()> {
        let n = self
            .script
            .find_label(name)
            .ok_or_else(|| Error::UnknownLabel(name.to_string()))?;
        self.pc = self.label_pc(n as i32)?;
        Ok(())
    }

    /// Argument `n` (from 1) of an engine opcode: stack slot `sp + n`.
    pub fn arg(&self, n: usize) -> Result<i32> {
        self.stack
            .get(self.sp + n)
            .copied()
            .ok_or(Error::OutOfRange {
                pc: self.pc,
                what: "stack slot",
                index: (self.sp + n) as i64,
            })
    }

    /// Argument `n` as a string constant, or `None` when the index is out
    /// of range (the engine passes a null string then).
    pub fn arg_str(&self, n: usize) -> Result<Option<String>> {
        let i = self.arg(n)?;
        Ok(self.string(i))
    }

    /// String constant `i`, or `None` out of range.
    pub fn string(&self, i: i32) -> Option<String> {
        let t = bsxx_format::script::CONSTANT_TABLE;
        if i < 0 || i as usize >= self.script.string_count(t) {
            return None;
        }
        self.script.string(t, i as usize).ok()
    }

    /// Calls a label by its name from outside the script: the next return
    /// comes back to where the script stands. `false` without such a label.
    pub fn call_named(&mut self, name: &str) -> Result<bool> {
        let Some(label) = self.script.find_label(name) else {
            return Ok(false);
        };
        if self.sp + 1 >= self.stack.len() {
            return Err(Error::StackOverflow { pc: self.pc });
        }
        let target = self.label_pc(label as i32)?;
        self.stack[self.sp] = self.pc as i32;
        self.stack[self.sp + 1] = self.label;
        self.sp += 2;
        self.pc = target;
        Ok(true)
    }

    fn label_pc(&self, n: i32) -> Result<usize> {
        let t = &self.script.tables[0];
        if n < 0 || n as usize >= t.list_size / 8 {
            return Err(Error::OutOfRange {
                pc: self.pc,
                what: "label",
                index: n as i64,
            });
        }
        let at = t.list_offset + n as usize * 8;
        let b = &self.script.bytes()[at..at + 4];
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }

    fn register(&mut self, pc: usize, r: i32) -> Result<&mut i32> {
        let len = self.registers.len();
        if r < 0 || r as usize >= len {
            return Err(Error::OutOfRange {
                pc,
                what: "register",
                index: r as i64,
            });
        }
        Ok(&mut self.registers[r as usize])
    }

    /// The place an operand names (not for immediates).
    fn place(&mut self, pc: usize, op: Operand) -> Result<&mut i32> {
        let (arr, what, index) = match op.kind {
            kind::GLOBAL => (&mut self.globals, "@ variable", op.value as i64),
            kind::VARIABLE => (&mut self.variables, "# variable", op.value as i64),
            kind::STACK => (
                &mut self.stack,
                "stack slot",
                op.value as i64 + self.sp as i64,
            ),
            kind::REGISTER => (&mut self.registers, "register", op.value as i64),
            kind::FLOAT => return Err(Error::FloatVariable { pc }),
            k => return Err(Error::BadOperand { pc, kind: k }),
        };
        if index < 0 || index as usize >= arr.len() {
            return Err(Error::OutOfRange { pc, what, index });
        }
        Ok(&mut arr[index as usize])
    }

    /// Reads an operand. `strings` allows kind 0x101, which only a move
    /// takes.
    fn read(&mut self, pc: usize, op: Operand, strings: bool) -> Result<i32> {
        match op.kind {
            kind::INT => Ok(op.value),
            kind::STRING if strings => Ok(op.value),
            _ => self.place(pc, op).map(|v| *v),
        }
    }

    /// Runs VM instructions until one the engine has to carry out.
    pub fn fetch(&mut self) -> Result<Fetched> {
        loop {
            let pc = self.pc;
            let code = self.script.code();
            if pc >= code.len() {
                return Err(Error::PcOutOfRange(pc as i64));
            }
            let opcode = code[pc];
            let len = instruction_len(&code[pc..])
                .filter(|&l| pc + l <= code.len())
                .ok_or(Error::UnknownOpcode { pc, opcode })?;
            let ops: Vec<u8> = code[pc + 1..pc + len].to_vec();
            let u32_at =
                |at: usize| u32::from_le_bytes([ops[at], ops[at + 1], ops[at + 2], ops[at + 3]]);
            let i32_at = |at: usize| u32_at(at) as i32;
            let operand = |at: usize| Operand {
                kind: u16::from_le_bytes([ops[at], ops[at + 1]]),
                value: i32_at(at + 2),
            };
            match opcode {
                0x00 => {
                    self.reset()?;
                    return Ok(Fetched::Reset);
                }
                0x01 => {
                    self.pc += 1;
                    return Ok(Fetched::Quit);
                }
                0x02 => return Ok(Fetched::Close),
                0x03 => self.pc = self.label_pc(i32_at(0))?,
                0x04 => self.pc = u32_at(0) as usize,
                0x05 | 0x06 => {
                    let r0 = *self.register(pc, 0)?;
                    let taken = (r0 != 0) == (opcode == 0x05);
                    if self.tracing {
                        self.flow.push(Flow::Branch { pc, taken });
                    }
                    self.pc = if taken { u32_at(0) as usize } else { pc + 5 };
                }
                0x07 | 0x08 => {
                    self.pending = (self.label_pc(i32_at(0))? as u32, opcode == 0x08);
                    self.pc += 5;
                }
                0x09 => {
                    let label = i32_at(0);
                    if self.sp + 1 >= self.stack.len() {
                        return Err(Error::StackOverflow { pc });
                    }
                    let target = self.label_pc(label)?;
                    self.stack[self.sp] = (pc + 5) as i32;
                    self.stack[self.sp + 1] = self.label;
                    self.sp += 2;
                    if self.tracing {
                        self.flow.push(Flow::Call {
                            pc,
                            label: label as u32,
                        });
                    }
                    self.pc = target;
                }
                0x0A => {
                    if self.sp < 2 {
                        return Err(Error::StackUnderflow { pc });
                    }
                    self.sp -= 2;
                    self.label = self.stack[self.sp + 1];
                    let to = self.stack[self.sp];
                    if to < 0 {
                        return Err(Error::PcOutOfRange(to as i64));
                    }
                    if self.tracing {
                        self.flow.push(Flow::Return {
                            pc,
                            to: to as usize,
                        });
                    }
                    self.pc = to as usize;
                }
                0x0B => {
                    self.sp = 0;
                    self.pc += 1;
                }
                0x0C..=0x11 | 0x13..=0x19 | 0x3A..=0x3C => {
                    let r = i32_at(1);
                    let a = self.read(pc, operand(5), false)?;
                    let b = self.read(pc, operand(11), false)?;
                    let v = match opcode {
                        0x0C => (a > b) as i32,
                        0x0D => (a < b) as i32,
                        0x0E => (a >= b) as i32,
                        0x0F => (a <= b) as i32,
                        0x10 => (a != b) as i32,
                        0x11 => (a == b) as i32,
                        0x13 => a | b,
                        0x14 => a & b,
                        0x15 => a.wrapping_add(b),
                        0x16 => a.wrapping_sub(b),
                        0x17 => a.wrapping_mul(b),
                        0x18 | 0x19 if b == 0 => return Err(Error::DivideByZero { pc }),
                        0x18 => a.wrapping_div(b),
                        0x19 => a.wrapping_rem(b),
                        0x3A => a ^ b,
                        0x3B => a.wrapping_shl(b as u32 & 31),
                        _ => a.wrapping_shr(b as u32 & 31),
                    };
                    *self.register(pc, r)? = v;
                    self.pc += len;
                }
                0x12 => {
                    let r = i32_at(1);
                    let dst = operand(5);
                    if dst.kind == kind::INT || dst.kind == kind::STRING {
                        return Err(Error::BadOperand { pc, kind: dst.kind });
                    }
                    let v = self.read(pc, operand(11), true)?;
                    *self.place(pc, dst)? = v;
                    *self.register(pc, r)? = v;
                    self.pc += len;
                }
                0x1A | 0x3D => {
                    let r = i32_at(1);
                    let a = self.read(pc, operand(5), false)?;
                    *self.register(pc, r)? = if opcode == 0x1A { a.wrapping_neg() } else { !a };
                    self.pc += len;
                }
                0x1B | 0x1C => {
                    let r = i32_at(1);
                    let step = if opcode == 0x1B { 1 } else { -1 };
                    let place = self.place(pc, operand(5))?;
                    *place = place.wrapping_add(step);
                    let v = *place;
                    *self.register(pc, r)? = v;
                    self.pc += len;
                }
                0x1D => {
                    let kind = ops[0];
                    let msg = Message {
                        kind,
                        message: u32_at(1),
                        name: if kind >= 1 { i32_at(5) } else { -1 },
                        names: match kind {
                            2 => (0..u32_at(9) as usize)
                                .map(|i| u32_at(13 + 4 * i))
                                .collect(),
                            3 => (0..u32_at(9) as usize)
                                .map(|i| u32_at(17 + 4 * i))
                                .collect(),
                            _ => Vec::new(),
                        },
                        extra: if kind == 3 { i32_at(13) } else { -1 },
                    };
                    if kind > 3 {
                        return Err(Error::Format(format!("message kind {kind} at {pc:#x}")));
                    }
                    if self.message_ring.len() == MESSAGE_RING {
                        self.message_ring.pop_front();
                    }
                    self.message_ring.push_back(pc);
                    self.pc += len;
                    return Ok(Fetched::Message(msg));
                }
                0x33 => {
                    let kind = self.arg(1)?;
                    let arg2 = self.arg(2)?;
                    let mut choice = Choice {
                        id: i32_at(0),
                        kind,
                        value: arg2,
                        target: i32_at(4),
                        extra: i32_at(8),
                    };
                    if kind == -1 {
                        choice.value = 0;
                        choice.target = arg2;
                    } else if kind >= 0 {
                        choice.target = self.label_pc(choice.target)? as i32;
                    }
                    self.choices.push(choice);
                    self.pc += len;
                }
                0x34 => {
                    self.select_operand = i32_at(0);
                    self.pc += len;
                    return Ok(Fetched::Engine {
                        opcode,
                        operands: ops,
                    });
                }
                0x38 => {
                    let n = u32_at(0);
                    self.label = n as i32;
                    if self.pending.0 as usize == pc {
                        self.pending = (0, false);
                    }
                    self.pc += len;
                    return Ok(Fetched::Label(n));
                }
                0x1E..=0x32 | 0x35..=0x37 | 0x39 | 0x3E..=0x41 => {
                    self.pc += len;
                    return Ok(Fetched::Engine {
                        opcode,
                        operands: ops,
                    });
                }
                _ => return Err(Error::UnknownOpcode { pc, opcode }),
            }
        }
    }
}

#[cfg(test)]
mod tests;
