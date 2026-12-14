# Avanzamento del piano PG, 14 dicembre 2026

Tutto il lavoro è sul branch `claude/elegant-maxwell-o8h1i8`. Sta in cartelle nuove o in
file che l'altra sessione non tocca. Le richieste per il compilatore sono in
`notes/FOR_COMPILER_SESSION.md` (11 sezioni, con riproduttori in `notes/repros/`).

## Correttezza del compilatore: nessun bug trovato

| Strumento | Cosa controlla | Risultato |
|---|---|---|
| `tools/difftest` | 88 programmi del repo in 8 configurazioni (debug, release, clang, senza moves, 4 unità C, senza contratti, ASan+UBSan) | 0 differenze |
| `tools/pgsmith` | programmi casuali con interprete di riferimento in Python (array, struct, mappe, slice pattern, iteratori fusi) | 300 programmi × 8 configurazioni, 0 differenze |
| `tools/soundness` | prove del verificatore su interi, bound e overflow, con verità nota | 300 programmi, 358 claim veri provati, **0 claim falsi provati** |
| `tools/soundness/arrays.py` | stessa cosa su array con `forall` e invarianti | 500 funzioni, 0 prove false |

## Verificatore: corretto, ma incompleto in punti precisi

Prova solo 1 claim vero su 5 sugli array. Ho individuato tre lacune, ognuna con un
riproduttore:

- invarianti `Bool` (`invariant ok`);
- letture `xs[j]` e `xs[0]` con `j == 0`;
- sostituzione di `i == n` in un prodotto all'uscita di un ciclo.

## Prestazioni

- **AWFY** (`bench/awfy/`, 10 benchmark, C scritto a mano): sul calcolo in virgola mobile PG
  è alla pari col C (mandelbrot 1.02x, nbody 1.06x). Sulle strutture collegate è da 1.17x
  (storage) a 4.88x (list) più lento. La causa principale è il reference counting
  sulle strutture collegate (con callgrind: 5-6x istruzioni). Ho proposto la *borrow
  inference* e il "move out of place".
- **perfprobe** (44 idiomi): 5 casi quadratici, tutti con una forma lineare equivalente.
  Sono in `docs/PERFORMANCE.md` e nella card:
  - coda FIFO con `[x, ..rest]`;
  - `get_or` + `push` + `set` sulle mappe;
  - copia-modifica-riscrivi su un elemento di array;
  - copia-modifica-riscrivi su un campo `Option`.
- Il `fib` 0.09x di `bench/RESULTS.md` è un artefatto di GCC: con clang PG è più lento.
- `Map.remove` è 5-8x più lento di `set`.

## Agenti (PG-Eval)

| Set | Senza documentazione | Con la card | Con card + compilatore |
|---|---|---|---|
| facile (20) | 2/20 | 20/20 | 20/20 |
| difficile (20) | 11/20 | 18-19/20 | 19/20 |
| held-out (15) | 12/15 | 14/15, **15/15** con la card attuale (Haiku) | |
| Vericoding (15, prove obbligatorie) | | 11/15 (Sonnet) | **15/15** (Sonnet e Haiku) |

`pg fix` non ha mai recuperato un task: i suggerimenti del compilatore non contengono
edit applicabili. Questo è il miglioramento più economico tra quelli misurati.

## Cose nuove per gli agenti

- La card (`docs/CARD.md`, 7.1 KB) è verificata da `tools/card/check_card.py`.
- `llms.txt`.
- `pg mcp` serve la card e la documentazione come risorse e include la card nelle
  istruzioni.
- Uno skill per agenti (`skills/pg/`).
- `tools/vacuity` trova contratti provati che non dicono nulla: 0 casi nel repo.

## Solidità: tre programmi veri (`apps/`)

Tre programmi scritti come li scriverebbe un utente, ognuno confrontato con un modello
in Python che definisce l'output giusto.

| Programma | Cosa fa | Correttezza | Velocità |
|---|---|---|---|
| `lisp` | interprete Scheme (closure, tail call, 43 builtin) | 4 programmi di test ok; errori chiari su tipi, arità, overflow | 2.8-6.9x più veloce dello stesso interprete in Python |
| `ledger` | contabilità a partita doppia su SQLite (FFI) | 100k transazioni: saldi e report identici al modello; rollback su import fallito | import 100k: 818 ms contro 1203 ms di Python |
| `logstat` | analisi di log web, sequenziale e parallela | 1M righe: output identico a Python e Rust | 1150 ms (740 ms in parallelo) contro 3180 Python e 600 Rust |

Hanno trovato 9 problemi (`apps/FINDINGS.md`), uno corretto subito (ordine di link),
più la collisione dei nomi dei moduli corretta prima (ora E0002). I più importanti per
l'altra sessione: array `const` ricostruiti a ogni uso, verificatore che ignora le
costanti ≥ 2^60 (`Int.MIN` non dimostrabile), `split` che copia ogni campo, `par_map`
che scala solo 1.6x su 4 core. Sono in `notes/FOR_COMPILER_SESSION.md` §14.

## Stabilità

- `STABILITY.md` e `CHANGELOG.md`: **bozze da approvare** nella radice del repository.
- E0002 ha due significati (carattere inatteso e import duplicato): va separato prima di
  promettere che un codice d'errore non cambia mai.
- Workflow notturno (`.github/workflows/nightly.yml`): difftest, pgsmith, EMI,
  soundness, doctest, i tre programmi e perfci, con un seme nuovo ogni giorno.
- `pgreduce` provato dall'inizio alla fine: 106 righe ridotte a 8 in 62 s.
- Campagne: EMI 200 programmi e 5611 mutazioni, 0 errori; soundness altri 600 programmi
  (2350 postcondizioni), 739 vere dimostrate e **0 false dimostrate**.

## Le 7 lacune corrette (14 dicembre)

| # | Lacuna | Risultato |
|---|---|---|
| 1 | Array `const` ricostruiti a ogni uso | costruiti una volta: 10M letture da ~2 s a 9 ms |
| 2 | Verificatore cieco oltre 2^60 | `Int.MIN`/`Int.MAX` usabili nelle prove; nessuna prova falsa su 300 programmi |
| 3 | Chiamate su letterali non valutate | `char_count("0") == 1` dimostrato; un letterale che viola un contratto è errore di compilazione |
| 4 | `split` lento | ~25% più veloce; il resto richiede stringhe "vista" |
| 5 | Parallelo 1,6x | 2,7x su 4 core; logstat parallelo batte Rust sequenziale (302 contro 455 ms) |
| 6 | Librerie di sistema nel manifest | `libs = ["sqlite3"]` |
| 7 | Niente aritmetica controllata, stack di debug corto | `checked_add/sub/mul/pow`; ricorsione a 1 milione di livelli anche in debug |

## Cosa resta

- Approvare (o correggere) STABILITY e CHANGELOG; scegliere la LICENSE.
- Corpus verificato (stile MultiPL-T).
- Doctest con marcatori: richiede di toccare la documentazione dell'altra sessione.
- La CI GitHub è ferma per il billing dal 14 dicembre: finché non riparte, anche il
  workflow notturno non gira.
