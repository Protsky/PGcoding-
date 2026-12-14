# PG: analisi dettagliata per arrivare a 9/10

Stato al 14 dicembre 2026, ramo `claude/funny-dirac-zu5dke`. Tutti i numeri di questo
documento sono stati misurati oggi sulla versione attuale, salvo dove è indicato
diversamente.

## 0. Cosa vuol dire "9"

Un 9 non si ottiene aggiungendo funzionalità. Si ottiene quando un esterno può dire:
"lo installo, gira dove mi serve, è veloce quanto promette, non mi tradisce, e altri lo
usano". Propongo quindi criteri di uscita misurabili: il 9 è raggiunto quando valgono
**tutti**.

| # | Criterio | Oggi | Obiettivo |
|---|---|---|---|
| C1 | CI verde su Linux, macOS e Windows, a ogni push | nessuna esecuzione riuscita nelle ultime 100 | 4 settimane consecutive verdi |
| C2 | Release con tag e binari scaricabili | 0 tag, 0 release | `v0.6.0` con binari per 3 sistemi |
| C3 | Nessuna sonda `SUPERLINEAR` in `tools/perfprobe` | 7 sonde superlineari | 0 |
| C4 | Are-We-Fast-Yet: media geometrica PG/C | 1,93x (massimo 4,88x) | ≤ 1,4x, nessuno oltre 2,5x |
| C5 | Verificatore: affermazioni vere dimostrate (oracolo `soundness.py`) | 51% (367/713) | ≥ 65%, sempre 0 false |
| C6 | Verificatore: affermazioni vere sugli array (`arrays.py`) | 28% (119/428) | ≥ 50% |
| C7 | I 5 repro di `notes/repros/` dimostrati | 9 dimostrati, 21 a runtime | tutti dimostrati |
| C8 | Caso di studio embedded (`case_studies/embedded`) | 10/26 dimostrati, 3,6x C | ≥ 22/26, ≤ 1,5x C |
| C9 | Valutazione con agenti AI ripetibile | 1 esecuzione, solo Claude | ≥ 3 esecuzioni, ≥ 2 famiglie di modelli, intervalli di confidenza |
| C10 | Uso reale esterno | 0 utenti | ≥ 5 persone esterne, ≥ 3 programmi non scritti da noi |

C1, C2 (in parte) e C10 dipendono da te; il resto posso farlo io (sezione 7).

## 1. Affidabilità e infrastruttura (voto attuale 8 → obiettivo 9)

**Stato.**
- `ci.yml` è completo: test nativi, backend tcc, WASI p1/p2, thread, ASAN/UBSan, il
  compilatore in WebAssembly, macOS e Windows.
- Però GitHub non lo esegue: tutti i job falliscono con 0 passi, per la fatturazione
  dell'account.
- Ogni verifica di questi giorni è avvenuta a mano in sessione, su Linux x86-64.

**Lacune.**
1. macOS e Windows non sono verificati da quando esiste la CI: il punto d'ingresso su
   thread (stack da 256 MiB), `PG_STACK_MB`, i percorsi e il linking di `libs` non sono
   mai stati provati lì.
2. Nessuna release: chi installa con `install.sh` / `install.ps1` non ha un binario
   firmato o una versione fissa.
3. Nessun test su ARM (Apple Silicon, Linux aarch64).
4. Nessun revisore umano ha letto il codice (circa 43.000 righe fra compilatore,
   runtime e libreria standard).

**Interventi.**
| Intervento | Chi | Stima |
|---|---|---|
| Riattivare GitHub Actions (fatturazione o limite di spesa) | tu | 5 minuti |
| Correggere ciò che si rompe su macOS/Windows al primo giro | io | 1-2 sessioni |
| Aggiungere `macos-14` (ARM) e `ubuntu-24.04-arm` alla matrice | io | poche ore |
| Tag `v0.6.0` e `release.yml` (esiste già) con binari | io prepara, tu approvi | poche ore |
| Revisione esterna di `verify.rs` e del runtime (le parti dove un errore è silenzioso) | una persona esterna | — |

## 2. Prestazioni (7,5 → 9)

**Stato misurato.**
- Calcoli su array (`bench/`): media geometrica 0,97x del C; esclusa `fib`, vanno da
  0,64x a 1,31x. Ottimo.
- Are-We-Fast-Yet (`bench/awfy`): media geometrica **1,93x**, con picchi di 4,88x
  (`list`), 4,33x (`richards`) e 4,12x (`towers`).
- `tools/perfprobe` segnala **7 forme di codice superlineari**:

| Sonda | Crescita per input 4x | Causa (note in `notes/FOR_COMPILER_SESSION.md`) |
|---|---|---|
| `option_field_modify` | 19,9x | §10: lettura da un "posto" (campo, elemento) trattenuta invece che spostata |
| `hashmap_get_push_set` / `map_get_push_set` | 17,6x / 17,8x | §9: `get_or` + `push` + `set` copia il gruppo |
| `queue_front_slice` | 16,3x | §8: `while let [x, ..rest] = q` copia a ogni pop |
| `array_elem_copy_modify_store` | 13,7x | §10 |
| `map_set_remove` | 7,4x | §4: `Map.remove` lento |
| `sorted_strings` | 6,7x | da analizzare |

Sono le trappole peggiori: un programma corretto diventa 20 volte più lento senza che
l'autore (umano o agente) se ne accorga.

**Interventi, in ordine di resa.**
1. **Spostare fuori da un posto che viene riscritto** (§10). Quando un campo o un
   elemento viene letto e poi riassegnato su ogni percorso prima di essere riletto, si
   sposta invece di trattenerlo. Elimina 3-4 sonde e serve anche a `towers`.
   *Rischio medio*: tocca `lastuse.rs` e `uniq.rs`; va coperto da difftest e da nuove
   sonde. Stima: 2 sessioni.
2. **Parametri presi in prestito, dedotti dal compilatore** (§6, come Lean 4). Un
   parametro solo letto o percorso non viene trattenuto dal chiamante né rilasciato dal
   chiamato. Effetto stimato su `list`: da 5,4x a 2,4x le istruzioni del C. Aiuta anche
   `richards` e `bounce`.
   *Rischio alto*: un errore qui diventa un use-after-free. Va provato sotto ASAN su
   tutto il corpus. Stima: 3 sessioni.
3. **`Deque[T]` nel prelude** e pop dal fronte in O(1) (§8). Corregge `richards`
   (35% delle sue istruzioni) e le code BFS. *Rischio basso*. Stima: 1 sessione.
4. **`Map.remove`** (§4) e **`sorted_strings`**: profilare e correggere. Stima: 1 sessione.
5. **Benchmark onesti.**
   - Annotare la riga `fib` di `bench/RESULTS.md` (0,09x è un effetto di GCC, §5),
     oppure aggiungere la variante C con controllo di overflow.
   - Ripetere AWFY con 10 esecuzioni e riportare la varianza.
   - Aggiungere clang come secondo compilatore di riferimento.

   Stima: poche ore.

**Uscita:** C3 e C4.

## 3. Verificatore (7,5 → 9)

**Stato misurato.**
- Solidità: in tutte le campagne di questi giorni (circa 1.500 programmi generati,
  5.611 mutazioni, 5.760 esecuzioni del nuovo fuzz sui tipi a larghezza fissa) **0
  affermazioni false dimostrate**. È il punto più forte del progetto.
- Completezza: dimostra il 51% delle affermazioni vere in generale e solo il 28% di
  quelle sugli array; il caso embedded ne dimostra 10 su 26.

**Lacune, con il repro che le dimostra.**
| Lacuna | Repro | Effetto |
|---|---|---|
| `ensures` su parametri `inout` e su campi di struct mai dimostrati | `verify_inout_ensures.pg` (2/7) | ogni ring buffer, macchina a stati o controller resta a runtime |
| Letture dello stesso array a indici uguali non riconosciute uguali | `verify_array_read_congruence.pg` (0/3) | il massimo di un array non si dimostra |
| Invariante `Bool` mai preservato | `verify_bool_invariant.pg` (3/7) | "tutti gli elementi soddisfano P", il caso più comune per gli agenti |
| Uguaglianza non sostituita in un prodotto | `verify_exit_substitution.pg` (2/3) | le somme chiuse falliscono all'uscita del ciclo |
| `&`, `^`, `<<`, `min`, `max` non modellati | `verify_bitops_minmax.pg` (2/10) | CRC, checksum, saturazioni |
| Houdini non propone invarianti dai `forall` né `k <= i` per i contatori | §7 | gran parte del 72% mancante sugli array |

**Interventi, in ordine di resa.**
1. **`inout` ed `ensures` su campi** (§12.1): il più importante per il codice reale.
   Stima: 1-2 sessioni.
2. **Congruenza sulle letture di array** (`xs[a] == xs[b]` se `a == b`; aggiornamento
   dopo `xs[i] = v`) e **sostituzione nei prodotti** (§11.2-3). Stima: 1-2 sessioni.
3. **Modelli di candidati per Houdini** (§7): limiti del `forall` per l'indice,
   `0 <= acc <= i` per i contatori, indice implicito nei `for x in xs`. Ogni candidato
   viene comunque verificato, quindi il rischio per la solidità è nullo. Stima:
   1 sessione.
4. **Operazioni sui bit e min/max** (§12.2-3): regole semplici e solide. Stima:
   mezza sessione.
5. **Invariante `Bool`** (§11.1): probabilmente un'ipotesi non assunta a inizio
   iterazione. Stima: mezza sessione.

**Regola di lavoro:** ogni passo va accompagnato da un'estensione dell'oracolo che genera
proprio quella forma, con affermazioni vere e false ai limiti, come fatto oggi per i
tipi a larghezza fissa.

**Uscita:** C5, C6, C7, C8.

## 4. AI-native (8,5 → 9)

**Stato.**
- La scheda di una pagina porta i compiti facili al 100% e quelli difficili al 90-95%.
- Con il compilatore come strumento, i 15 compiti di verifica passano al 100% sia con
  Sonnet sia con Haiku.

**Lacune metodologiche** (sono queste che oggi impediscono a un esterno di credere ai
numeri):
1. Una sola esecuzione per condizione: non c'è varianza.
2. Solo modelli Claude.
3. Compiti scritti dagli stessi autori della scheda; il set "held-out" è stato scritto
   dopo, ma dallo stesso processo.
4. Manca un confronto con un linguaggio di riferimento (gli stessi compiti in Python o
   Rust con lo stesso agente). Senza, "il 95%" non dice se PG aiuta o è solo facile.

**Interventi.**
1. Rendere `evals/run.py` ripetibile: semi fissi, 3-5 esecuzioni, intervalli di
   confidenza. Stima: 1 sessione.
2. Stessi compiti in Rust e Python come baseline. Stima: 1 sessione.
3. Esecuzione con almeno un modello non Claude. Serve una chiave API di un altro
   fornitore: **dipende da te**.
4. 20 compiti nuovi scritti da una persona esterna. **Dipende da te.**
5. Diagnostiche ancora mancanti: `impl[T] Stack[T]` (sintassi di Rust, oggi errore
   generico) e varianti `Json` senza prefisso. Stima: poche ore.

**Uscita:** C9.

## 5. Linguaggio e libreria standard (7 → 8,5)

Non serve un 9 qui per il 9 complessivo, ma alcune mancanze le noterà chiunque scriva un
programma vero:
- `Deque[T]` (vedi 2.3) e un `Set[T]` ordinato, se non esiste.
- Stringhe "vista" per `split`/`slice`: rimandate (motivo in
  `notes/FOR_COMPILER_SESSION.md` §17). Da riprendere solo se un programma reale lo
  richiede; un'alternativa più sicura è un tipo `StrView` esplicito, che non cambi
  `PgStr`.
- Libreria standard: 8 moduli. Per programmi reali mancano almeno un modulo `fs` più
  ricco (directory, metadati), `process` (lanciare comandi), `env` e `random`
  (verificare quali esistono già nel prelude prima di aggiungerli).
- Un gestore di pacchetti con registro esiste (`regserver.rs`), ma il registro è vuoto.

## 6. Maturità ed ecosistema (4 → 7)

È l'area più debole, e quasi tutto dipende da te:
1. **Release** `v0.6.0` con note (CHANGELOG pronto).
2. **Uso tuo, per settimane**, su programmi che ti servono davvero; ogni intoppo va
   aperto come issue.
3. **Utenti esterni**: un post (Hacker News "Show HN", r/ProgrammingLanguages, Lobsters)
   con link al playground. Serve dopo C1-C4, altrimenti la prima impressione la danno
   proprio i problemi noti.
4. **Pagina "limiti noti"** in README: dice cosa non fa e dove è lento. Paradossalmente
   aumenta la fiducia.

## 7. Piano in fasi

| Fase | Contenuto | Chi | Durata stimata |
|---|---|---|---|
| 0 | Riattivare GitHub Actions | tu | subito |
| 1 | Correzioni macOS/Windows; matrice ARM; nota su `fib`; benchmark con varianza | io | 2-3 sessioni |
| 2 | Prestazioni: `Deque`, spostamento dai posti (§10), `Map.remove`, `sorted_strings` → 0 sonde superlineari | io | 4-5 sessioni |
| 3 | Verificatore: `inout`/campi, congruenza, Houdini, bit e min/max, `Bool` | io | 5-6 sessioni |
| 4 | Parametri presi in prestito (§6) → AWFY ≤ 1,4x | io | 3 sessioni |
| 5 | Valutazione con agenti ripetibile, baseline Rust/Python | io (+ chiave di un altro modello da te) | 2 sessioni |
| 6 | Release `v0.6.0`, pagina limiti noti | io prepara, tu approvi | 1 sessione |
| 7 | Uso reale e utenti esterni | tu | settimane |

Ordine scelto: prima ciò che rende credibile il resto (CI), poi le trappole che un utente
trova subito (crescite superlineari), poi le garanzie (verificatore), infine
l'ottimizzazione più rischiosa (prestiti) quando la CI la protegge su tutti i sistemi.

## 8. Rischi

- **I prestiti dedotti (fase 4) possono introdurre use-after-free.** Mitigazione:
  ASAN su tutto il corpus, difftest e la CI su 3 sistemi prima del merge.
- **Il verificatore più potente è anche più lento.** Oggi i limiti dei tipi costano il
  2%; ogni passo va misurato allo stesso modo (verifica di `tests/run` più le app,
  prima e dopo).
- **Rischio di "ottimizzare il voto"**: migliorare i numeri degli oracoli scritti da noi
  senza che migliori l'esperienza reale. Per questo C10 (utenti esterni) non si può
  sostituire con altro.

## 9. Sintesi

Con le fasi 1-6, che posso fare io in circa 15-20 sessioni, PG arriva a circa **8,7**:
tecnicamente da 9 su prestazioni, verificatore e onestà dei numeri. Il passo da 8,7 a 9
non è tecnico. Servono la CI accesa, una release e persone che non siamo noi a usarlo.
