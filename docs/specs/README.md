# Specs and decision entries

A spec says how one area works. Its decision entries say why the code is the way it is. The code has no comments (`make check` fails on one), so a reason lives here or nowhere.

## Ask before you read code

```sh
make specs_ask Q="why does an order keep its price"   # ranked sections with file and line
make specs_why FILE=src/orders/price.ts               # the decisions that govern one file
make specs_log SINCE=2026-01-01                 # decisions by date, newest first
make check_change                                  # check this change against the specs
make tasks_list SPEC=orders.md                       # what is done and what is missing (guide: tasks.md)
```

Search is by keyword, with no model and no network. Ask with the words of the code: a file, a function, a limit. An empty answer is not proof that no decision exists: ask once more with other words, then run `make specs_why`.

## A decision entry

One decision is one `###` heading under `## Decisions` in the spec of its area. The heading states the decision itself, so it can be read alone. Seven labels, in this order, one or two short lines each:

```md
### An order keeps the price of the day it was placed

- **What**: `Order.total` is stored when the order is placed and never computed again.
- **Why**: A later price change altered old invoices, and an invoice must not change.
- **Who**: The buyer who opens an old invoice; the code that reads `Order.total`.
- **When**: 2026-01-10, accepted.
- **Where**: `src/orders/price.ts` (`placeOrder`), `src/orders/order.ts`.
- **How**: `placeOrder` copies the catalog price into the order row.
- **How much**: One more column. A price correction needs a credit note.
```

- _What_: the rule or behavior, in one sentence.
- _Why_: the reason, with the failure that the decision prevents. No real reason, no entry.
- _Who_: the person or the code that it affects.
- _When_: `YYYY-MM-DD, accepted`, `YYYY-MM-DD, proposed`, `YYYY-MM-DD, recorded` (the date of the source, when nobody knows the date of the decision), or `YYYY-MM-DD, replaced by [new entry](file.md#anchor)`. A replaced entry stays.
- _Where_: the files it governs, in backticks, from the repository root. Symbols go in parentheses after their file. `make check` fails on a path or a symbol that does not exist.
- _How_: how the code does it. Name the function, never line numbers.
- _How much_: cost, limits and impact, with numbers.

Do not write what the code already says, the history of a bug fix, or a plan. A decision that depends on another links to it: `[text](other.md#anchor)`. Decisions for the whole product go in `docs/architecture/`.

A fact of the code whose reason nobody knows goes under `## Facts of the code with no recorded reason`. Never invent a reason.

## A feature entry

`docs/specs/features/<area>.md` lists every feature, one `##` heading each:

```md
## Order invoice

- **Id**: `orders.invoice`
- **What**: The buyer downloads the invoice of an order.
- **State**: ready
- **Where**: `src/orders/invoice.ts`, `src/orders/invoice-page.tsx`
- **Tests**: `tests/e2e/invoice.e2e.ts` "downloads the invoice of an old order"
- **Spec**: [Invoices](../orders.md#invoices)
```

- _Id_: unique, `<area>.<feature>[.<part>]`.
- _State_: `ready`, or `planned: <reason>`, `noSource: <reason>`, `notApplicable: <reason>`. A product with variants (platforms, brands, games) names them in `variants` of `specs.json`; each variant then has its own label in place of _State_, and _Tests_ is `<variant> <reference>; <variant> <reference>`.
- _Where_: every source file of the feature, or its folder.
- _Tests_: one named test, or `none`.

## When you change code

1. `make specs_why FILE=<path>` for each file that you change.
2. A change that makes an entry wrong edits that entry in the same commit. A change that replaces a decision adds the new entry and sets the old one to `replaced by`.
3. A new decision that the code cannot show gets an entry in the same commit.
4. `make check_change` before the push. It fails on a changed file that belongs to no feature, a feature that grows with no test, and a change to a file of `decision_required` with no decision entry. When such a change holds no decision, write `No-Decision: <reason>` in the commit message.
