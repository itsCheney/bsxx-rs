//! Call traces of BSXX runs, and their diff.
//!
//! A trace lists the engine calls of a run in order. One JSON document, one
//! call per line; see `docs/trace.md`. The original program's side is
//! written by `tools/trace/probe.py`, this runtime's by `bsxx-tool run
//! --trace`; [`diff`] compares two of them.

pub mod diff;

use serde_json::Value;
use std::fmt::Write as _;

pub const FORMAT: &str = "silky-trace";
pub const VERSION: u64 = 1;

/// A call argument: a number or a string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    Int(i64),
    Str(String),
}

/// One call.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Call {
    pub tick: Option<u64>,
    pub script: Option<String>,
    pub pc: Option<u64>,
    pub call: String,
    pub args: Vec<Arg>,
    pub result: Option<Value>,
}

impl Call {
    pub fn new(call: &str, args: Vec<Arg>) -> Call {
        Call {
            call: call.to_string(),
            args,
            ..Call::default()
        }
    }
}

/// Who wrote the trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Producer {
    /// `runtime` or `original`.
    pub kind: String,
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub producer: Producer,
    pub game: Option<String>,
    pub notes: Vec<String>,
    pub calls: Vec<Call>,
}

fn json_str(s: &str) -> String {
    Value::String(s.to_string()).to_string()
}

fn arg_json(a: &Arg) -> String {
    match a {
        Arg::Int(v) => v.to_string(),
        Arg::Str(s) => json_str(s),
    }
}

fn call_json(c: &Call) -> String {
    let mut s = String::from("{");
    let mut sep = "";
    let mut field = |s: &mut String, k: &str, v: String| {
        let _ = write!(s, "{sep}\"{k}\":{v}");
        sep = ",";
    };
    if let Some(t) = c.tick {
        field(&mut s, "tick", t.to_string());
    }
    if let Some(x) = &c.script {
        field(&mut s, "script", json_str(x));
    }
    if let Some(p) = c.pc {
        field(&mut s, "pc", p.to_string());
    }
    field(&mut s, "call", json_str(&c.call));
    if !c.args.is_empty() {
        let a: Vec<String> = c.args.iter().map(arg_json).collect();
        field(&mut s, "args", format!("[{}]", a.join(",")));
    }
    if let Some(r) = &c.result {
        field(&mut s, "result", r.to_string());
    }
    s.push('}');
    s
}

impl Trace {
    /// The file text, laid out like the probe's: header keys one per line,
    /// then the calls, one per line.
    pub fn to_json(&self) -> String {
        let p = &self.producer;
        let mut s = String::from("{\n");
        let _ = writeln!(s, "  \"format\": \"{FORMAT}\",");
        let _ = writeln!(s, "  \"version\": {VERSION},");
        let _ = writeln!(
            s,
            "  \"producer\": {{\"kind\": {}, \"name\": {}, \"version\": {}}},",
            json_str(&p.kind),
            json_str(&p.name),
            json_str(&p.version)
        );
        if let Some(g) = &self.game {
            let _ = writeln!(s, "  \"game\": {},", json_str(g));
        }
        if !self.notes.is_empty() {
            let n: Vec<String> = self.notes.iter().map(|n| json_str(n)).collect();
            let _ = writeln!(s, "  \"notes\": [{}],", n.join(", "));
        }
        if self.calls.is_empty() {
            s.push_str("  \"calls\": []\n");
        } else {
            let lines: Vec<String> = self
                .calls
                .iter()
                .map(|c| format!("    {}", call_json(c)))
                .collect();
            let _ = write!(s, "  \"calls\": [\n{}\n  ]\n", lines.join(",\n"));
        }
        s.push_str("}\n");
        s
    }

    /// Reads a trace; a file of another format or version is refused.
    pub fn from_json(text: &str) -> Result<Trace, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        if v["format"] != FORMAT {
            return Err(format!("not a {FORMAT} file"));
        }
        if v["version"] != VERSION {
            return Err(format!("trace version {} is not read", v["version"]));
        }
        let text_of = |x: &Value| x.as_str().map(str::to_string);
        let producer = Producer {
            kind: text_of(&v["producer"]["kind"]).unwrap_or_default(),
            name: text_of(&v["producer"]["name"]).unwrap_or_default(),
            version: text_of(&v["producer"]["version"]).unwrap_or_default(),
        };
        let notes = v["notes"]
            .as_array()
            .map(|a| a.iter().filter_map(text_of).collect())
            .unwrap_or_default();
        let list = v["calls"].as_array().ok_or("no calls list")?;
        let mut calls = Vec::with_capacity(list.len());
        for (i, c) in list.iter().enumerate() {
            let err = |what: &str| format!("call {i}: {what}");
            let name = c["call"].as_str().ok_or_else(|| err("no call name"))?;
            let mut args = Vec::new();
            for a in c["args"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
                args.push(match a {
                    Value::String(s) => Arg::Str(s.clone()),
                    n => Arg::Int(n.as_i64().ok_or_else(|| err("argument is not a number"))?),
                });
            }
            calls.push(Call {
                tick: c["tick"].as_u64(),
                script: text_of(&c["script"]),
                pc: c["pc"].as_u64(),
                call: name.to_string(),
                args,
                result: c.get("result").cloned(),
            });
        }
        Ok(Trace {
            producer,
            game: text_of(&v["game"]),
            notes,
            calls,
        })
    }
}

/// A call on one line, for the diff's output.
pub fn show(c: &Call) -> String {
    let mut s = String::new();
    if let Some(t) = c.tick {
        let _ = write!(s, "@{t} ");
    }
    match (&c.script, c.pc) {
        (Some(x), Some(p)) => {
            let _ = write!(s, "{x}:{p} ");
        }
        (Some(x), None) => {
            let _ = write!(s, "{x} ");
        }
        (None, Some(p)) => {
            let _ = write!(s, "pc {p:#x} ");
        }
        (None, None) => {}
    }
    s.push_str(&c.call);
    let args: Vec<String> = c
        .args
        .iter()
        .map(|a| match a {
            Arg::Int(v) => v.to_string(),
            Arg::Str(t) => format!("{t:?}"),
        })
        .collect();
    let _ = write!(s, "({})", args.join(", "));
    if let Some(r) = &c.result {
        let _ = write!(s, " -> {r}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace(calls: Vec<Call>) -> Trace {
        Trace {
            producer: Producer {
                kind: "runtime".into(),
                name: "test".into(),
                version: "1".into(),
            },
            game: Some("G".into()),
            notes: vec!["a note".into()],
            calls,
        }
    }

    #[test]
    fn round_trip_and_layout() {
        let mut c = Call::new(
            "message",
            vec![Arg::Str("こんにちは\"".into()), Arg::Int(-3)],
        );
        c.pc = Some(4096);
        let t = trace(vec![c, Call::new("reset", vec![])]);
        let text = t.to_json();
        assert!(text.starts_with("{\n  \"format\": \"silky-trace\",\n  \"version\": 1,\n"));
        assert!(text.contains(
            "  \"producer\": {\"kind\": \"runtime\", \"name\": \"test\", \"version\": \"1\"},\n"
        ));
        assert!(text.contains("  \"notes\": [\"a note\"],\n"));
        assert!(text.contains(
            "    {\"pc\":4096,\"call\":\"message\",\"args\":[\"こんにちは\\\"\",-3]},\n    {\"call\":\"reset\"}\n  ]\n"
        ));
        assert_eq!(Trace::from_json(&text).unwrap(), t);
        let empty = trace(vec![]);
        assert_eq!(Trace::from_json(&empty.to_json()).unwrap(), empty);
    }

    #[test]
    fn other_formats_are_refused() {
        assert!(Trace::from_json("{\"format\":\"x\",\"version\":1,\"calls\":[]}").is_err());
        assert!(
            Trace::from_json("{\"format\":\"silky-trace\",\"version\":2,\"calls\":[]}").is_err()
        );
    }
}
