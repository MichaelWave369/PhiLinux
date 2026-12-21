# R02: local shell subset

The UTF-8 lexer builds typed jobs, commands, arguments, linear expansions
and redirections, bounded at 4 KiB input, 256 tokens, 32 jobs and 32 words
per stage. The R02 executor preflights every job, including inactive
branches: pipes, redirections and wildcard expansion are reserved for R03,
not handed to a system shell. Dynamic command names are refused. Commands
execute only virtual builtins, with no inherited environment or terminal
escape events. `clear` emits a UI flag.

Unquoted backslashes quote the next character except newline. Single quotes
are literal; double quotes expand `$NAME`, `${NAME}` and `$?` and permit
shell-like escaping of double quotes, dollar signs and backslashes.
Expansion creates one string: no field splitting, shell rescan or command
substitution. Unset variables expand to an empty string. Prefix assignments
affect only that command; assignment-only jobs persist. Stored variables
are private to the shell. `;` and newline sequence jobs; `&&` and `||` have
equal precedence with left-to-right evaluation. Only the implemented
extensions are accepted. Here documents, substitutions, host commands and
shell comments are refused, not silently executed or reinterpreted.

Supported builtins: `echo` (optional leading `-n`), `printf` (`%s`,
`%d`, `%%`, `\\n`, `\\t`, escaped backslash), `env` (sorted display),
`true`, `false`, `help`, `which`/`type` (a single virtual name),
`history` (16 records), and `clear`. Returns 0 success, 1 false/not
found, 2 usage; structural/scope refusals have a typed error, no history
or variable mutation. This is deliberately not Bash or host execution.
