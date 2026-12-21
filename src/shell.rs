//! R02 typed, bounded, host-independent shell. No native process execution.
use std::collections::BTreeMap;
use std::fmt;

pub const MAX_SOURCE: usize = 4096;
pub const MAX_OUTPUT: usize = 65536;
const MAX_TOKENS: usize = 256;
const MAX_WORDS: usize = 32;
const MAX_JOBS: usize = 32;
const MAX_HISTORY: usize = 16;
const MAX_ENV: usize = 32;
const MAX_VALUE: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellError {
    pub code: &'static str,
    pub at: usize,
}
impl fmt::Display for ShellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.code, self.at)
    }
}
impl std::error::Error for ShellError {}
pub(crate) fn error(code: &'static str, at: usize) -> ShellError {
    ShellError { code, at }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Atom {
    Literal(String, bool), // true only for unquoted, unescaped source
    Variable(String),
    Status,
    Glob(char),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word(pub Vec<Atom>);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectKind {
    Input,
    Output,
    Append,
    Error,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redirect {
    pub kind: RedirectKind,
    pub target: Word,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub name: String,
    pub value: Word,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub name: Option<String>,
    pub args: Vec<Word>,
    pub assignments: Vec<Assignment>,
    pub redirects: Vec<Redirect>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Always,
    OnSuccess,
    OnFailure,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub condition: Condition,
    pub stages: Vec<Command>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub jobs: Vec<Job>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Word(Word),
    Semi,
    And,
    Or,
    Pipe,
    Redirection(RedirectKind),
}

fn name_first(c: char) -> bool {
    c == '_' || c.is_ascii_alphabetic()
}
fn name_rest(c: char) -> bool {
    name_first(c) || c.is_ascii_digit()
}
fn valid_name(s: &str) -> bool {
    let mut chars = s.chars();
    s.len() <= 64 && chars.next().is_some_and(name_first) && chars.all(name_rest)
}
fn literal(word: &mut Word, c: char, syntax: bool) {
    if let Some(Atom::Literal(s, flag)) = word.0.last_mut() {
        if *flag == syntax {
            s.push(c);
            return;
        }
    }
    word.0.push(Atom::Literal(c.to_string(), syntax));
}
fn read_variable(
    chars: &[(usize, char)],
    pos: &mut usize,
    word: &mut Word,
) -> Result<(), ShellError> {
    let at = chars[*pos].0;
    *pos += 1;
    match chars.get(*pos).map(|t| t.1) {
        Some('?') => {
            word.0.push(Atom::Status);
            *pos += 1;
        }
        Some('(') => return Err(error("UNSUPPORTED_SUBSTITUTION", at)),
        Some('{') => {
            *pos += 1;
            let start = *pos;
            while chars.get(*pos).is_some_and(|p| name_rest(p.1)) {
                *pos += 1;
            }
            let name: String = chars[start..*pos].iter().map(|p| p.1).collect();
            if !valid_name(&name) || chars.get(*pos).map(|p| p.1) != Some('}') {
                return Err(error("INVALID_VARIABLE", at));
            }
            *pos += 1;
            word.0.push(Atom::Variable(name));
        }
        Some(c) if name_first(c) => {
            let start = *pos;
            while chars.get(*pos).is_some_and(|p| name_rest(p.1)) {
                *pos += 1;
            }
            let name: String = chars[start..*pos].iter().map(|p| p.1).collect();
            if !valid_name(&name) {
                return Err(error("INVALID_VARIABLE", at));
            }
            word.0.push(Atom::Variable(name));
        }
        Some(c) if c.is_ascii_digit() || matches!(c, '$' | '!' | '@' | '#' | '*' | '-') => {
            return Err(error("UNSUPPORTED_PARAMETER", at))
        }
        _ => literal(word, '$', false),
    }
    Ok(())
}
fn lex(source: &str) -> Result<Vec<(usize, Token)>, ShellError> {
    if source.len() > MAX_SOURCE {
        return Err(error("SOURCE_LIMIT", 0));
    }
    if source
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        return Err(error("CONTROL_CHARACTER", 0));
    }
    let chars: Vec<_> = source.char_indices().collect();
    let mut pos = 0;
    let mut tokens = Vec::new();
    let mut word: Option<(usize, Word)> = None;
    let mut quote: Option<(usize, char)> = None;
    while pos < chars.len() {
        let (at, c) = chars[pos];
        let next = chars.get(pos + 1).map(|p| p.1);
        if let Some((_, q)) = quote {
            if c == q {
                quote = None;
                pos += 1;
                continue;
            }
            let w = &mut word.as_mut().expect("quoted word").1;
            if q == '"' {
                match c {
                    '$' => {
                        read_variable(&chars, &mut pos, w)?;
                        continue;
                    }
                    '`' => return Err(error("UNSUPPORTED_SUBSTITUTION", at)),
                    '\\' if next.is_some_and(|x| matches!(x, '"' | '\\' | '$' | '`')) => {
                        literal(w, next.expect("escaped"), false);
                        pos += 2;
                        continue;
                    }
                    '\\' if next == Some('\n') => {
                        return Err(error("UNSUPPORTED_LINE_CONTINUATION", at))
                    }
                    _ => {}
                }
            }
            literal(w, c, false);
            pos += 1;
            continue;
        }
        if matches!(c,'>'|'<') && word.as_ref().is_some_and(|(_,w)| {
            matches!(w.0.as_slice(),[Atom::Literal(fd,true)] if !fd.is_empty() && fd.bytes().all(|x| x.is_ascii_digit()))
        }) {
            return Err(error("UNSUPPORTED_FILE_DESCRIPTOR",at));
        }
        let operator = match (c, next, word.is_none()) {
            ('2', Some('>'), true) => Some((Token::Redirection(RedirectKind::Error), 2)),
            ('>', Some('>'), _) => Some((Token::Redirection(RedirectKind::Append), 2)),
            ('<', Some('<' | '(' | '>'), _) | ('>', Some('(' | '&' | '|'), _) => {
                return Err(error("UNSUPPORTED_REDIRECTION", at))
            }
            ('>', _, _) => Some((Token::Redirection(RedirectKind::Output), 1)),
            ('<', _, _) => Some((Token::Redirection(RedirectKind::Input), 1)),
            ('&', Some('&'), _) => Some((Token::And, 2)),
            ('|', Some('|'), _) => Some((Token::Or, 2)),
            ('|', Some('&'), _) => return Err(error("UNSUPPORTED_OPERATOR", at)),
            ('|', _, _) => Some((Token::Pipe, 1)),
            (';', Some(';'), _) => return Err(error("UNSUPPORTED_OPERATOR", at)),
            (';', _, _) | ('\n', _, _) => Some((Token::Semi, 1)),
            _ => None,
        };
        if let Some((op, len)) = operator {
            if let Some((a, w)) = word.take() {
                tokens.push((a, Token::Word(w)));
            }
            if !(c == '\n'
                && (tokens.is_empty() || tokens.last().is_some_and(|p| p.1 == Token::Semi)))
            {
                tokens.push((at, op));
            }
            pos += len;
        } else if matches!(c, ' ' | '\t' | '\r') {
            if let Some((a, w)) = word.take() {
                tokens.push((a, Token::Word(w)));
            }
            pos += 1;
        } else {
            let w = &mut word.get_or_insert((at, Word(Vec::new()))).1;
            match c {
                '\'' | '"' => {
                    quote = Some((at, c));
                    pos += 1;
                }
                '\\' => {
                    let n = next.ok_or(error("MISSING_ESCAPE", at))?;
                    if n == '\n' {
                        return Err(error("UNSUPPORTED_LINE_CONTINUATION", at));
                    }
                    literal(w, n, false);
                    pos += 2;
                }
                '$' => read_variable(&chars, &mut pos, w)?,
                '*' | '?' => {
                    w.0.push(Atom::Glob(c));
                    pos += 1;
                }
                '(' | ')' | '`' | '&' | '{' | '}' | '[' | ']' | '~' => {
                    return Err(error("UNSUPPORTED_OPERATOR", at))
                }
                '#' if w.0.is_empty() => return Err(error("UNSUPPORTED_COMMENT", at)),
                _ => {
                    literal(w, c, true);
                    pos += 1;
                }
            }
        }
        if tokens.len() > MAX_TOKENS {
            return Err(error("TOKEN_LIMIT", at));
        }
    }
    if let Some((at, _)) = quote {
        return Err(error("UNCLOSED_QUOTE", at));
    }
    if let Some((a, w)) = word.take() {
        tokens.push((a, Token::Word(w)));
    }
    if tokens.len() > MAX_TOKENS {
        return Err(error("TOKEN_LIMIT", source.len()));
    }
    Ok(tokens)
}

fn assignment(word: &Word) -> Option<Assignment> {
    if let Some(Atom::Literal(first, true)) = word.0.first() {
        if let Some((key, value)) = first.split_once('=') {
            if valid_name(key) {
                let mut atoms = Vec::new();
                if !value.is_empty() {
                    atoms.push(Atom::Literal(value.to_owned(), true));
                }
                atoms.extend_from_slice(&word.0[1..]);
                return Some(Assignment {
                    name: key.to_owned(),
                    value: Word(atoms),
                });
            }
        }
    }
    None
}
fn command(tokens: &[(usize, Token)], p: &mut usize) -> Result<Command, ShellError> {
    let begin = *p;
    let mut name = None;
    let mut args = Vec::new();
    let mut assignments = Vec::new();
    let mut redirects = Vec::new();
    while let Some((at, token)) = tokens.get(*p) {
        match token {
            Token::Word(word) => {
                if name.is_none() {
                    if let Some(a) = assignment(word) {
                        assignments.push(a);
                    } else if word.0.len() == 1 {
                        match &word.0[0] {
                            Atom::Literal(value, true) if valid_name(value) => {
                                name = Some(value.clone())
                            }
                            _ => return Err(error("COMMAND_MUST_BE_STATIC", *at)),
                        }
                    } else {
                        return Err(error("COMMAND_MUST_BE_STATIC", *at));
                    }
                } else {
                    args.push(word.clone());
                }
            }
            Token::Redirection(kind) => {
                *p += 1;
                let Some((_, Token::Word(target))) = tokens.get(*p) else {
                    return Err(error("MISSING_REDIRECT_TARGET", *at));
                };
                if redirects.iter().any(|r: &Redirect| {
                    r.kind == *kind
                        || matches!(
                            (r.kind, kind),
                            (RedirectKind::Output, RedirectKind::Append)
                                | (RedirectKind::Append, RedirectKind::Output)
                        )
                }) {
                    return Err(error("DUPLICATE_REDIRECTION", *at));
                }
                redirects.push(Redirect {
                    kind: *kind,
                    target: target.clone(),
                });
            }
            _ => break,
        }
        if args.len() + assignments.len() > MAX_WORDS {
            return Err(error("WORD_LIMIT", *at));
        }
        *p += 1;
    }
    if *p == begin || (name.is_none() && !redirects.is_empty()) {
        return Err(error(
            "MISSING_COMMAND",
            tokens.get(begin).map_or(0, |v| v.0),
        ));
    }
    Ok(Command {
        name,
        args,
        assignments,
        redirects,
    })
}

pub fn parse(source: &str) -> Result<Program, ShellError> {
    let tokens = lex(source)?;
    let mut p = 0;
    let mut jobs = Vec::new();
    let mut condition = Condition::Always;
    while p < tokens.len() {
        let mut stages = vec![command(&tokens, &mut p)?];
        while let Some((_, Token::Pipe)) = tokens.get(p) {
            p += 1;
            stages.push(command(&tokens, &mut p)?);
            if stages.len() > 8 {
                return Err(error("STAGE_LIMIT", 0));
            }
        }
        if stages.len() > 1 && stages.iter().any(|s| s.name.is_none()) {
            return Err(error("ASSIGNMENT_IN_PIPE", 0));
        }
        jobs.push(Job { condition, stages });
        if jobs.len() > MAX_JOBS {
            return Err(error("JOB_LIMIT", 0));
        }
        if let Some((at, op)) = tokens.get(p) {
            condition = match op {
                Token::And => Condition::OnSuccess,
                Token::Or => Condition::OnFailure,
                Token::Semi => Condition::Always,
                _ => return Err(error("UNEXPECTED_TOKEN", *at)),
            };
            p += 1;
            if p == tokens.len() && condition != Condition::Always {
                return Err(error("MISSING_COMMAND", *at));
            }
        }
    }
    Ok(Program { jobs })
}

pub const BUILTINS: &[&str] = &[
    "clear", "echo", "env", "false", "help", "history", "printf", "true", "type", "which",
];
pub(crate) fn should_run(condition: Condition, status: i32) -> bool {
    match condition {
        Condition::Always => true,
        Condition::OnSuccess => status == 0,
        Condition::OnFailure => status != 0,
    }
}
pub(crate) fn has_glob(w: &Word) -> bool {
    w.0.iter().any(|a| matches!(a, Atom::Glob(_)))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shell {
    pub(crate) environment: BTreeMap<String, String>,
    pub(crate) history: Vec<String>,
    pub(crate) status: i32,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellResult {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: i32,
    pub clear: bool,
}
impl Shell {
    pub fn status(&self) -> i32 {
        self.status
    }
    pub fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }
    pub fn history(&self) -> &[String] {
        &self.history
    }
    pub(crate) fn remember(&mut self, source: &str) {
        if !source.trim().is_empty() {
            if self.history.len() == MAX_HISTORY {
                self.history.remove(0);
            }
            self.history.push(source.to_owned());
        }
    }

    pub fn execute(&mut self, source: &str) -> Result<ShellResult, ShellError> {
        let program = parse(source)?;
        for job in &program.jobs {
            if job.stages.len() != 1 {
                return Err(error("PIPE_REQUIRES_R03", 0));
            }
            let command = &job.stages[0];
            if !command.redirects.is_empty() || command.args.iter().any(has_glob) {
                return Err(error("REDIRECT_OR_GLOB_REQUIRES_R03", 0));
            }
            if command
                .name
                .as_ref()
                .is_some_and(|name| !BUILTINS.contains(&name.as_str()))
            {
                return Err(error("UNSUPPORTED_COMMAND", 0));
            }
            if command.assignments.iter().any(|a| has_glob(&a.value)) {
                return Err(error("UNSUPPORTED_ASSIGNMENT_GLOB", 0));
            }
        }
        let mut workspace = self.clone();
        workspace.remember(source);
        let mut result = ShellResult {
            status: workspace.status,
            ..ShellResult::default()
        };
        for job in program.jobs {
            if !should_run(job.condition, result.status) {
                continue;
            }
            let command = &job.stages[0];
            let env = workspace.assigned(&command.assignments)?;
            if let Some(name) = &command.name {
                let args = command
                    .args
                    .iter()
                    .map(|w| expand(w, &workspace.environment, workspace.status))
                    .collect::<Result<Vec<_>, _>>()?;
                let outcome = builtin(name, &args, &env, &workspace.history, BUILTINS);
                append(&mut result.stdout, &outcome.stdout, MAX_OUTPUT)?;
                append(&mut result.stderr, &outcome.stderr, MAX_OUTPUT)?;
                result.status = outcome.status;
                result.clear |= outcome.clear;
            } else {
                workspace.environment = env;
                result.status = 0;
            }
            workspace.status = result.status;
        }
        *self = workspace;
        Ok(result)
    }

    pub(crate) fn assigned(
        &self,
        changes: &[Assignment],
    ) -> Result<BTreeMap<String, String>, ShellError> {
        let mut env = self.environment.clone();
        for a in changes {
            if has_glob(&a.value) {
                return Err(error("UNSUPPORTED_ASSIGNMENT_GLOB", 0));
            }
            let value = expand(&a.value, &env, self.status)?;
            env.insert(a.name.clone(), value);
            if env.len() > MAX_ENV {
                return Err(error("ENVIRONMENT_LIMIT", 0));
            }
        }
        Ok(env)
    }
}

pub(crate) fn expand(
    word: &Word,
    env: &BTreeMap<String, String>,
    status: i32,
) -> Result<String, ShellError> {
    let mut value = String::new();
    for atom in &word.0 {
        match atom {
            Atom::Literal(s, _) => value.push_str(s),
            Atom::Variable(k) => {
                if let Some(s) = env.get(k) {
                    value.push_str(s);
                }
            }
            Atom::Status => value.push_str(&status.to_string()),
            Atom::Glob(c) => value.push(*c),
        }
        if value.len() > MAX_VALUE {
            return Err(error("EXPANSION_LIMIT", 0));
        }
    }
    Ok(value)
}

pub(crate) fn append(target: &mut Vec<u8>, bytes: &[u8], limit: usize) -> Result<(), ShellError> {
    if target
        .len()
        .checked_add(bytes.len())
        .is_none_or(|n| n > limit)
    {
        return Err(error("OUTPUT_LIMIT", 0));
    }
    target.extend_from_slice(bytes);
    Ok(())
}
fn printf(args: &[String]) -> Option<String> {
    let format = args.first()?;
    let mut chars = format.chars();
    let mut values = args[1..].iter();
    let mut result = String::new();
    while let Some(c) = chars.next() {
        match c {
            '%' => match chars.next()? {
                '%' => result.push('%'),
                's' => result.push_str(values.next()?),
                'd' => result.push_str(&values.next()?.parse::<i64>().ok()?.to_string()),
                _ => return None,
            },
            '\\' => match chars.next()? {
                'n' => result.push('\n'),
                't' => result.push('\t'),
                '\\' => result.push('\\'),
                _ => return None,
            },
            _ => result.push(c),
        }
        if result.len() > MAX_OUTPUT {
            return None;
        }
    }
    if values.next().is_some() {
        return None;
    }
    Some(result)
}

pub(crate) fn failure(status: i32, message: &str) -> ShellResult {
    ShellResult {
        status,
        stderr: format!("{message}\n").into_bytes(),
        ..ShellResult::default()
    }
}
pub(crate) fn builtin(
    name: &str,
    args: &[String],
    env: &BTreeMap<String, String>,
    history: &[String],
    available: &[&str],
) -> ShellResult {
    let mut value = ShellResult::default();
    let mut result = None;
    match name {
        "true" => {}
        "false" => value.status = 1,
        "echo" => {
            result = Some(if args.first().is_some_and(|s| s == "-n") {
                args[1..].join(" ")
            } else {
                args.join(" ") + "\n"
            });
        }
        "printf" => {
            result = printf(args);
            if result.is_none() {
                return failure(2, "printf: unsupported format or arguments");
            }
        }
        "env" if args.is_empty() => {
            result = Some(env.iter().map(|(k, v)| format!("{k}={v}\n")).collect())
        }
        "history" if args.is_empty() => {
            result = Some(
                history
                    .iter()
                    .enumerate()
                    .map(|(i, h)| format!("{} {}\n", i + 1, h.replace('\n', "\\n")))
                    .collect(),
            )
        }
        "clear" if args.is_empty() => value.clear = true,
        "help" if args.is_empty() => result = Some(available.join(" ") + "\n"),
        "which" | "type" if args.len() == 1 => {
            if available.contains(&args[0].as_str()) {
                result = Some(if name == "which" {
                    format!("virtual:{}\n", args[0])
                } else {
                    format!("{} is a virtual utility\n", args[0])
                });
            } else {
                return failure(1, "utility not found");
            }
        }
        _ => return failure(2, "unsupported utility arguments"),
    }
    if let Some(s) = result {
        if s.len() > MAX_OUTPUT {
            return failure(2, "output limit");
        }
        value.stdout = s.into_bytes();
    }
    value
}
