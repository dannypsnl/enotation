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

A run of non-delimiter characters is a number when its whole text has a number's shape, and an identifier otherwise; a lone `.` is neither, as in Racket. A run ending in `:`, such as `name:`, is a label, not an identifier; only quoting makes it an identifier: `|name:|`. A lone `:` is still an identifier.

### Containers

| Kind | Examples |
| --- | --- |
| list | `(a b)` `[a b]` `(window "main" size: 10)` |
| vector | `#(a b)` `#[a b]` |
| set | `#{a b}` |
| object (or table) | `{name: "esn", version: 4,}` |

Object keys are identifiers; a trailing comma is allowed. The `:` after a key may touch it, as in `name:`, or stand apart, as in `name :`; this is unambiguous because no plain identifier ends in `:`.

### Labels

A list holds positional elements, then named entries: `(window "main" size: 10 visible: #t)`. A label is an identifier with `:` touching it, `size:`, or a quoted identifier with `:` touching it, `|x y|:`; each label takes exactly the next notation as its value. Entries are ordered by key, so `(f a: 1 b: 2)` and `(f b: 2 a: 1)` are equal values, and a key may appear once.

Each label is checked on its own, so a mistake is reported where it is:

- `(f a:)`: expected a value for `a:`
- `(f a: b: 1)`: expected a value for `a:`, found label `b:`
- `(f a: 1 x)`: positional element after named entry `a:`
- `#(a: 1)`: label `a:` is allowed only in a list

A `:` standing apart stays an identifier, so `(define x : i32 1)` is five elements. A list and an object stay distinct: `(a: 1)` is not `{a: 1}`, and `()` is not `{}`.

### Tags

`#:prefix/name notation` tags a notation, as in `#:time/instant "2026-01-01T00:00:00Z"`. Names without a prefix are reserved; the reserved tags are `keyword` and the quotes below.

### Keywords

`#:keyword name` is a keyword: the reserved tag `keyword` over an identifier. Two forms are sugar for it, expanded while parsing:

- `#:[a b]` stands for `#:keyword a #:keyword b`, spliced among the positional elements of a list, vector or set: `(struct point (x y) #:[mutable transparent] guard: check)`.
- `#:{a b}` stands for the set `#{#:keyword a #:keyword b}`, and goes wherever a notation goes, such as the value of a label: `(f flags: #:{mutable transparent})`.

Printing gathers adjacent keywords back into `#:[…]`, and a set holding only keywords into `#:{…}`.

### Quoting

Quotes are reserved tags: `'x` is `#:quote x`.

| Sugar | Tag |
| --- | --- |
| `'x` `` `x `` `,x` `,@x` | `#:quote x` `#:quasiquote x` `#:unquote x` `#:unquote-splicing x` |
| `#'x` `` #`x `` `#,x` `#,@x` | `#:syntax x` `#:quasisyntax x` `#:unsyntax x` `#:unsyntax-splicing x` |

### Comments

`;` runs to the end of the line. `#;` skips the next notation.

### Binary canonical encoding

The encoding is of values, not of how they were written: equal values encode to identical bytes, so an encoding can be hashed, compared, or signed. A notation becomes a value first; `1/0` and a list or object with a duplicate key have no value and are reported with their span.

- One tag byte per kind. Lengths are minimal unsigned LEB128. Integers are minimal big-endian two's complement.
- `1.50` = `1.5`, `-0.0` = `0.0`, `10/20` = `1/2`, `4/2` = `2`, `(a)` = `[a]`, `'x` = `#:quote x`.
- Set elements are deduplicated and sorted by their encodings. Object keys and list labels are sorted.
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
| `0B` | list | count, elements, then entry count, key (length, UTF-8) and value per entry |
| `0C` `0D` | vector, set | count, elements |
| `0E` | object | count, then key (length, UTF-8) and value per entry |
| `0F` | tagged, quotes included | tag name (length, UTF-8), the tagged value |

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
