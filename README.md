# enotation

This project provides an extended s-notation (or s-expression), so called "esn". Includes

1. parser
2. notation definition

## Format

### Atoms

| Kind | Examples |
| --- | --- |
| boolean | `#t` `#f` |
| character | `#\a` `#\λ` `#\space` `#\newline` `#\tab` `#\return` `#\u{1F600}` |
| integer | `42` `-7` `1_000_000`, any size |
| rational | `1/3` `-22/7` |
| decimal | `3.14` `-.5` `1.50`, exact to the last digit |
| special float | `+inf.0` `-inf.0` `+nan.0` |
| string | `"tab\there"`, escapes `\" \\ \n \t \r \0 \u{1F600}` |
| identifier | `define` `->` `set!` `#%app` `5a` `...` `\|with spaces\|` |
| keyword | `#:mutable` `#:size`, distinct from the identifier `size` |

A run of non-delimiter characters is a number when its whole text has a number's shape, and an identifier otherwise; a lone `.` is neither, as in Racket, and neither is a run ending in `:`, such as `name:`, which only quoting can make an identifier: `|name:|`. A lone `:` is still an identifier.

### Containers

| Kind | Examples |
| --- | --- |
| list | `(a b)` `[a b]` |
| vector | `#(a b)` `#[a b]` |
| set | `#{a b}` |
| object (or table) | `{name: "esn", version: 4,}` |

Object keys are identifiers; a trailing comma is allowed. The `:` after a key may touch it, as in `name:`, or stand apart, as in `name :`; this is unambiguous because no plain identifier ends in `:`.

### Quoting

For data `'x` `` `x `` `,x` `,@x`, and for syntax `#'x` `` #`x `` `#,x` `#,@x`.

### Tags

`#^prefix/name notation` tags a notation, as in `#^time/instant "2026-01-01T00:00:00Z"`. Names without a prefix are reserved.

### Comments

`;` runs to the end of the line. `#;` skips the next notation.

### Binary canonical encoding

The encoding is of values, not of how they were written: equal values encode to identical bytes, so an encoding can be hashed, compared, or signed. A notation becomes a value first; `1/0` and an object with a duplicate key have no value and are reported with their span.

- One tag byte per kind. Lengths are minimal unsigned LEB128. Integers are minimal big-endian two's complement.
- `1.50` = `1.5`, `-0.0` = `0.0`, `10/20` = `1/2`, `4/2` = `2`, `(a)` = `[a]`.
- Set elements are deduplicated and sorted by their encodings. Object keys are sorted.
- Every value is self-delimiting, so a file is its values concatenated, and `ValueStream` reads them from a reader one at a time.
- The decoder rejects anything non-canonical and nesting deeper than 128.

| Tag | Kind | Body |
| --- | --- | --- |
| `00` `01` | `#f` `#t` | |
| `02` `03` `04` | `+nan.0` `+inf.0` `-inf.0` | |
| `05` | character | Unicode scalar value as varint |
| `06` | integer | length, bytes |
| `07` | rational | numerator, denominator (reduced, at least 2) |
| `08` | decimal | digits after the point as varint, then the signed digits as integer |
| `09` `0A` | string, identifier | length, UTF-8 |
| `0B` `0C` `0D` | list, vector, set | count, elements |
| `0E` | object | count, then key (length, UTF-8) and value per entry |
| `0F` | tagged | tag name (length, UTF-8), the tagged value |
| `10`–`17` | `'` `` ` `` `,` `,@` `#'` `` #` `` `#,` `#,@` | the quoted value |
| `18` | keyword | length, UTF-8 |

## Examples

`lunch.esn`

```racket
; three friends, one lunch
(define friends #{alice bob |chen wei|})

(define order
  {latte: #(2 4.50), scone: #(1 3.25)})

(define (share total) (* total 1/3))

`(receipt
   (paid-by ,@(set->list friends))
   (each ,(share 12.25))
   (currency #\€)
   (tip #f)
   (note "see you next week!\n")
   (number 340282366920938463463374607431768211457))

#;(refund everything)
```

### Rust API

```rust
use enotation::parse_notations;

let lunch = parse_notations(&std::fs::read_to_string("lunch.esn")?)?;
assert_eq!(lunch.len(), 4);
```

```rust
use enotation::{decode_value, encode_value, parse_notation};

let bill_alice_sent = parse_notation(r#"{to: bob, amount: 10.50, memo: "lunch"}"#)?.to_value()?;
let bill_bob_received = parse_notation(r#"{memo : "lunch", amount : 10.5, to : |bob|}"#)?.to_value()?;
assert_eq!(bill_alice_sent, bill_bob_received);

let signed_bytes = encode_value(&bill_alice_sent);
assert_eq!(signed_bytes, encode_value(&bill_bob_received));

let archived = decode_value(&signed_bytes)?;
assert_eq!(archived.to_string(), r#"{amount: 10.5, memo: "lunch", to: bob}"#);
```

```rust
use enotation::NotationStream;

let order_wire = "(order latte 2)\n(order scone 1)\n(close)".as_bytes();
let tickets = NotationStream::new(order_wire)
    .map(|ticket| ticket.map(|ticket| ticket.to_string()))
    .collect::<Result<Vec<_>, _>>()?;
assert_eq!(tickets, ["(order latte 2)", "(order scone 1)", "(close)"]);
```

```rust
use enotation::parse_notations;

let draft = "(define (greet name)\n  (string-append \"hello, \" name)";
let mistake = parse_notations(draft).unwrap_err();
assert_eq!(mistake.to_string(), "2:33: expected `)` before end of input");

let fixed = format!("{draft})");
let greet = &parse_notations(&fixed)?[0];
assert_eq!(greet.span.source_text(&fixed), fixed);
```
