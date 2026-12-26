# bfppc — the compiler

`bfppc` compiles Brainfuck source into a `.bff` bytecode container.

## Usage

```sh
bfppc <INPUT.bf> [OUTPUT.bff]
bfppc --native <INPUT.bf|INPUT.bff> [OUTPUT] [--runtime FILE]
```

## Options

| Option                | Meaning                                           |
| --------------------- | ------------------------------------------------- |
| `-o, --output <FILE>` | Output path, same as the positional form          |
| `-q, --quiet`         | Do not print the summary line                     |
| `--compat`            | Compile as plain Brainfuck: drop every bf++ token |
| `-h, --help`          | Print help                                        |
| `-V, --version`       | Print version                                     |

## Standalone executables (Windows and Linux)

`--native` bundles the interpreter and a complete `.bff`, not machine code
for the program. Build both binaries with `cargo build --release` or install
them together. Only the resulting executable is needed on the target machine.

```sh
bfppc --native hello.bf -o hello.exe       # Windows
bfppc --native hello.bff -o hello          # Linux
bfppc --native --runtime ./bfpp-linux hello.bf -o hello-linux
```

The default runtime is `bfpp` next to `bfppc`. For another target, supply a
trusted, unpackaged runner from the same build with `--runtime`. Its platform
and system library requirements apply. Set the execute bit after transferring
from Windows to Linux. Signed executables and macOS are not supported here.

The output must be a new file. By default the host replaces the input extension
with `.exe` on Windows or removes it on Linux. Use `-o FILE` for stdin.
`--compat` applies only to source; existing containers are validated and
copied unchanged. The runner reads the container from itself before parsing
CLI options, uses the default VM configuration and passes stdin, stdout and
the exit status through. Runner flags such as `--help` are ignored.

The file ends with the container length (little-endian u64) and `BFPPNAT1`.
Do not strip, sign or append data after packaging.

## Compatibility mode

`--compat` compiles in the Brainfuck dialect: every bf++ token is consumed and
dropped, so the program runs as plain Brainfuck.

```sh
bfppc --compat examples/registers.bf -o plain.bff
```

The result uses only opcodes `0x00`–`0x06`, so the container is written with
`FORMAT_VERSION` `1` rather than `2`. That is not a downgrade of the tool — it
is an honest label, and it means any 1.x runner can read the file. The compiler
version in the header still says `1.2.0`; the two axes are independent.

## Output path

The output defaults to the input path with a `.bff` extension:

| Input          | Default output  |
| -------------- | --------------- |
| `hello.bf`     | `hello.bff`     |
| `src/hello.bf` | `src/hello.bff` |
| `hello`        | `hello.bff`     |

Use `-` as the input to read source from stdin; the output then defaults to
stdout.

## Atomicity

A failed compile writes nothing. The output file is only created once the
bytecode is complete, so a syntax error never leaves a half-written `.bff`
behind.

## Examples

```sh
bfppc examples/hello.bf              # -> examples/hello.bff
bfppc examples/hello.bf out.bff
bfppc - < examples/hello.bf > hello.bff
bfppc -q examples/hello.bf
bfppc examples/registers.bf          # the register extension compiles too
```

## Summary line

On success, `bfppc` prints one line to stderr:

```
bfppc: examples/hello.bff: 244 bytes of bytecode, 280 bytes total, bf++ 1.2.0
```

`-q` suppresses it.

## What gets compiled

Source is decoded once into a flat instruction stream. Runs of one command
family fold into a single instruction, and loop targets are resolved by
backpatching. The result is wrapped in a 36-byte header with the magic `BFC\0`,
the compiler name and version, the bytecode length, and a CRC-32.

### Four folding families

| Family | Symbols | Folds into                | Bytes  |
| ------ | ------- | ------------------------- | ------ |
| add    | `+ -`   | `add i32`                 | 5      |
| move   | `> <`   | `move i32`                | 5      |
| radd   | `{ }`   | `radd i32`                | 5      |
| focus  | `^ v`   | up to three `up` / `down` | 1 each |

Families never merge across each other. `>+<` stays three instructions, and
`{+` stays two — they target different units, so folding them would change the
program.

`^ v` folds modulo four: `^^^^` compiles to nothing, `^v` compiles to nothing,
and a run keeps the direction the source wrote, so `vv` is two `down`s rather
than six `up`s.

### The bitwise families

`%` tokens fold by their algebra rather than by run length:

| Run      | Folds to | Reason       |
| -------- | -------- | ------------ |
| `%^%^`   | nothing  | self-inverse |
| `%~%~`   | nothing  | self-inverse |
| `%&%&`   | `%&`     | idempotent   |
| `%\|%\|` | `%\|`    | idempotent   |
| `%<%<`   | no fold  | not a law    |
| `%>%>`   | no fold  | not a law    |

Folding never crosses a focus change: `%&^%&` stays three instructions, because
the second `%&` targets a different register. A run that folds away does not
block it — `%&^^^^%&` still collapses to one `%&`, since `^^^^` emits nothing.

### Cost of the extension

| Source   | Bytecode            |
| -------- | ------------------- |
| 65 × `+` | `add 65` — 5 bytes  |
| 65 × `{` | `radd 65` — 5 bytes |
| `^`      | `up` — 1 byte       |
| `@`      | `load` — 1 byte     |

Register arithmetic folds exactly like tape arithmetic, so the two axes have the
same code density. Only `radd` carries an operand; the other six extension
instructions are single bytes.

### Loops

`[ ]` always tests the tape, so a register counter has to be stored to the tape
before the loop and loaded back after it. The compiler does not rewrite that for
you — it is a property of the instruction set, not a missed optimisation.

See [format](format.md) for the source syntax, the instruction set, and the
header layout.

## See also

- [bfpp](bfpp.md) — run the result
- [bfppdbg](bfppdbg.md) — debug the result
- [CHANGELOG](../CHANGELOG.md) — why the instruction set looks like this
