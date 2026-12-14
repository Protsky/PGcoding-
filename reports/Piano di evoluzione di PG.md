# PG diventa AI-native misurando, non promettendo

Il lavoro che fa avanzare di più PG verso "il miglior linguaggio AI-native veloce come C" non sta nel nucleo del compilatore, dove lavora già l'altra sessione, ma attorno a esso. Le priorità sono cinque. La prima è un **benchmark agentico (PG-Eval)** che misuri se gli agenti scrivono PG corretto e quanto aiuta ciascuno strumento MCP: oggi non esiste, e nessun linguaggio concorrente ne pubblica uno. La seconda è una **language card di al massimo 8 KB, con llms.txt**, costruita su esempi. La terza è un **server MCP con resources, prompts e un tool di lookup dei tipi e delle firme**. La quarta sono i **test indipendenti**: test differenziale fra backend, generatore di programmi casuali e oracolo di soundness del verificatore. Servono anche perché la CI GitHub non gira dal 2026-12-14 00:08Z per un problema di billing, quindi circa 90 commit non sono stati verificati da nessuno. La quinta è una **misura onesta delle prestazioni** che dica all'altra sessione dove PG perde contro C. L'evidenza giustifica questo ordine. Per linguaggi assenti dai dati di addestramento, un loop agentico con compilatore e test porta GPT-5 da 4,8 a 66,9 di pass@1 su Cangjie. Un riferimento sintattico di circa 2.100 token lo porta a 50,4. Rimuovere il solo lookup dei tipi costa 16 punti. Feature nuove del linguaggio non mostrano guadagni paragonabili. Tutto il lavoro proposto vive in directory nuove o in file "freddi" (`src/mcp.rs`, `bench/<lang>/`, `deploy/`). Ciò che richiede di toccare checker, codegen, runtime, prelude, SPEC o `tests/e2e.rs` va passato all'altra sessione come nota. La distribuzione (licenza, tag, repository pubblico, nicchia) è bloccata da decisioni che spettano solo al proprietario.

## PG 0.5.0 è ampio; mancano misure e distribuzione

Lo stato verificato sul repository il 2026-12-14 verso le 07:00 UTC (tip `b0a6b1b` del branch `claude/funny-dirac-zu5dke`, 172 commit dal 2026-12-13 16:12 UTC) è quello di un prototipo ampio. Comprende circa **33,7k righe di Rust**, un runtime C di 2.660 righe (`runtime/pg_runtime.h`), circa 5k righe di libreria standard PG in 9 moduli, **12 tool MCP**, un LSP, un verificatore (Fourier-Motzkin, invarianti di ciclo Houdini, prove di bounds sugli array, intervalli Float, SMT opzionale), un registry firmato, target WASI e circa 230 programmi di test. Esiste anche un fuzzer differenziale (`tests/fuzz.rs`) che confronta build debug e release, contratti Float e semantica degli array. Sui 10 benchmark di `bench/RESULTS.md` il tempo di PG va da **0,65x a 1,66x quello di C**: sieve 1,66x, mandelbrot 1,07x, nbody e fannkuch 1,06x, spectral 1,00x, sort 0,65x. Fib a 0,07x è un'anomalia di GCC, che fonde le chiamate ripetute. Le build release di PG mantengono i check di overflow, bounds e contratti, e tolgono solo quelli che il verificatore dimostra. Questi fatti vengono da `repo_state_and_conflicts.md`: `wc -l`, `git log` e probe sul binario `pg 0.5.0`.

I vuoti misurati riguardano gli artefatti, non il compilatore. Mancano llms.txt e una language card compatta: l'unico testo sul linguaggio rivolto agli agenti è `pg_doc module=language`, che restituisce l'intera SPEC di **75.309 byte, circa 19k token** (stima a 4 byte/token). Mancano MCP `resources/list` e `prompts/list`, che rispondono -32601. Manca un benchmark per agenti: l'unica traccia è il commit `2fa4996` "Fixes from an agent trial", senza task né punteggi. Il corpus di esempi conta 3 file in `examples/`. Mancano LICENSE, CHANGELOG, una politica di stabilità, tag e un branch `main`, quindi `release.yml` non è mai partito e `install.sh` non ha nulla da scaricare. Non c'è una grammatica per il constrained decoding, né snapshot test, né watch mode. Su 200 run recenti della CI, 65 sono riuscite, 92 fallite e 11 cancellate. L'ultima verde risale al **2026-12-14T00:08:16Z**, e le run successive falliscono in 1-2 s con "recent account payments have failed or your spending limit needs to be increased".

**Affermazioni superate da ricontrollare.** Una nota di memoria del 2026-12-13, scritta dopo il port di LocateMe e ripresa da alcune note di ricerca, elenca limiti che il repository ha già affrontato con commit successivi. Secondo quella nota il verificatore dimostrava 0 contratti Float, `pg_run` era solo -O0 e troncava a 64 KB, sort/Map/min/max sbagliavano con NaN, StrBuilder era quadratico, Float.to_str era circa 100x più lento di Rust, al profiler mancava il tempo del runtime C, mancavano atan2 e simili, e i property test non generavano NaN/inf. Oggi `pg_run` ha un'opzione `release` e un limite di **1 MiB** (`max_output_bytes=1048576`, che conserva testa e coda; commit `9970bfd`). Un probe con `release: true` ha funzionato e un probe di `pg_verify` riportava "2 proved, 0 left to run-time checks". I commit `c85ef9e` (ordine totale sui Float, costruzione lineare delle stringhe), `f6224c2` (formattazione Float 4x più veloce), `3ed39a0` (attribuzione del runtime nel profiler), `3f66e4c` (prove dei contratti Float), `be81137` (matematica Float), `433c47a` (property test con NaN/inf) ed `e539757` coprono gli altri punti. Nessuno di questi fix è stato ritestato uno per uno. Vanno quindi trattati come **probabilmente risolti, da verificare**, e il task P0-5 e il caso di studio P2-1 sono anche il modo di verificarli.

## Contesto e strumenti valgono più dell'addestramento per un linguaggio nuovo

PG parte da zero risorse, e la letteratura 2025-2026 dice cosa funziona in questo caso. In generazione zero-shot su linguaggi assenti dal training, Gleam e MoonBit ottengono circa **1% di pass@1 su McEval-Hard** con GPT-4o e o3-mini. La maggior parte dei fallimenti è sintattica: circa due terzi per GPT-4o e fino al 90% per o3-mini su Gleam ([arXiv 2606.16827](https://arxiv.org/html/2606.16827), accettato in IEEE TSE). Su CangjieBench GPT-5 diretto fa 4,8. Con un riferimento sintattico di 2.146 token nel prompt sale a **50,4**, e la quota di errori da "sintassi straniera" scende dall'83,9% al 30,0%. Con un agente (Codex CLI) che legge la documentazione, compila e corregge arriva a **66,9** ([arXiv 2603.14501](https://arxiv.org/html/2603.14501), ESEM 2026). L'ablazione di ILA-agent su Qwen3-Max (73,55 col set completo) quantifica il peso di ogni strumento: senza ricerca semantica **−20,0**, senza esecuzione dei test **−20,0**, senza TypeLookup **−16,1**, senza viste strutturali della documentazione −7,7. Un modello specializzato con fine-tuning si ferma a 34,84 ([arXiv 2602.06976](https://arxiv.org/html/2602.06976)). PyLang aggiunge un risultato pratico per la card: con Sonnet 4.5 la sola specifica dà il 16,5%, specifica più snippet il 40,3%, e una sola regola esplicita sull'indicizzazione porta al **58,0%** ([arXiv 2605.15607](https://arxiv.org/html/2605.15607v2)). Gli esempi battono la prosa, e un singolo gotcha documentato vale 18 punti.

La qualità del feedback conta più del numero di tentativi. Olausson et al. mostrano che, a parità di budget di token, la self-repair aggiunge poco (GPT-4 dal 66% al 71% con 7.000 token, GPT-3.5 nulla) e che un feedback migliore aiuta in ogni caso ([arXiv 2306.09896](https://arxiv.org/abs/2306.09896), ICLR 2024). Per PG questo significa che le diagnostiche JSON con fix, su cui l'altra sessione investe 14 degli ultimi 60 commit, sono la leva giusta. Oggi però nessuno misura se aiutano davvero. Dopo la sintassi, il fallimento residuo dominante è l'allucinazione di API: il **34,6%** dei fallimenti residui su CangjieBench. Questo giustifica un tool di lookup di firme e simboli della stdlib.

Il passaggio dei documenti va fatto con giudizio. Secondo l'unico esperimento controllato, che è di un vendor ed è senza dimensione del campione né varianza, un indice di documentazione compresso a 8 KB e sempre in contesto (AGENTS.md) raggiunge il **100%** sulle API Next.js assenti dal training. Una "skill" on-demand si ferma al 53%, o al 79% con istruzioni esplicite, ed è stata ignorata nel 56% dei casi ([Vercel](https://vercel.com/blog/agents-md-outperforms-skills-in-our-agent-evals)). Non c'è evidenza peer-reviewed che llms.txt migliori la correttezza del codice, anche se gli agenti di coding sono fra i fetcher più attivi ([discoveredlabs](https://discoveredlabs.com/blog/does-llms-txt-work-agent-facing-files-evidence), aggregazione secondaria). Un server MCP di documentazione può anche peggiorare i risultati: in un test aneddotico Claude Code passa da 738/1000 senza Context7 a 590/1000 con ([ZK docs](https://docs.zkoss.org/small-talk/2025/10/15/we-tested-context7.html)). Infine il confronto con i concorrenti: MoonBit, Mojo e Zero espongono diagnostiche strutturate, navigazione headless, skill e llms.txt, ma **nessuno pubblica tassi di successo degli agenti con e senza strumenti**. Le loro affermazioni sono del vendor o aneddotiche, come le 5 migrazioni su 5 riuscite di Mojo, senza baseline ([Modular](https://modular.com/blog/translating-to-mojo-via-ai-agents)). Un PG-Eval pubblico sarebbe quindi un fatto nuovo nel settore, non solo marketing.

Sul fronte "veloce come C", l'evidenza indica che servono prima la misura e poi le ottimizzazioni. Un generatore di programmi deterministici e privi di UB, più il test differenziale, è il metodo più provato per trovare miscompilazioni. Rustlantis ha trovato **22 bug** in rustc ([ralfj.de](https://ralfj.de/blog/2024/11/25/rustlantis.html)), YARPGen 83 in GCC, 62 in LLVM e 76 in ICC ([OOPSLA'20](https://users.cs.utah.edu/~regehr/yarpgen-oopsla20.pdf)). XDsmith ha trovato **10 bug di soundness** nel verificatore Dafny generando programmi il cui esito di verifica è noto in anticipo ([Amazon Science](https://cdn.amazon.science/d3/59/30251a9a487587b042c510007a33/testing-dafny-experience-paper.pdf)). Per le prestazioni, la sola dimensione dell'ambiente e l'ordine di link spostano i tempi di circa il 33%, una volta di quasi il 300% ([Mytkowicz et al.](https://huang.isis.vanderbilt.edu/cs8395/readings/producing-wrong-data.pdf)). I conteggi di istruzioni con Cachegrind variano dello 0,01-0,6%, contro circa il 150% delle mediane wall-clock su host carichi ([tak](https://tak.jdx.dev/guide/methodology); [Lean Zulip](https://leanprover-community.github.io/archive/stream/270676-lean4/topic/Highly.20nondeterministic.20instruction.20count.20in.20radar.3F.html)).

## Mappa dei conflitti: dove si può lavorare senza toccare l'altra sessione

L'altra sessione fa **8-16 commit l'ora** (172 in circa 15 ore). Negli ultimi 60 commit si contano circa 16 bug fix, 14 diagnostiche, 13 performance e 11 feature, e i più recenti riguardano quasi solo diagnostiche e posizionamento degli errori. Questa è la legenda di rischio usata nella lista, derivata dalla mappa caldo/freddo di `repo_state_and_conflicts.md`.

| Rischio | Significato | File tipici |
|---|---|---|
| **nessuno** | solo file o directory nuovi; il compilatore è usato come scatola nera via CLI/JSON/MCP | `evals/`, `tools/*`, `corpus/`, `bench/awfy/`, `llms.txt`, nuovi `tests/*.rs` (Cargo li scopre da solo) |
| **basso** | modifiche additive a file freddi (0 commit sugli ultimi 60), oppure sola lettura di file caldi | `src/mcp.rs`, `src/facts.rs`, `src/tools.rs`, `src/bindgen.rs`, `src/pkg.rs`, `deploy/`, `Dockerfile`, `release.yml`, `editors/`, `bench/<lang>/*` |
| **medio** | file freddo ma nel mandato "AI-native" dell'altra sessione, oppure serve una riga di registrazione in un file tiepido | `docs/AGENTS.md`, `src/main.rs` (dispatch CLI e `include_str!` dei moduli std), `README.md` |
| **alto: non toccare, passare come nota** | modificati in 9-36 degli ultimi 60 commit | `docs/SPEC.md` (36/60), `tests/e2e.rs` (24), `src/check.rs` (21), `src/codegen.rs` (17), `runtime/pg_runtime.h` (14), `docs/ERRORS.md` (13), `std/prelude.pg`, `src/check/calls.rs`, `docs/DESIGN.md`, `docs/PRELUDE.md`, `src/verify.rs` (fronte attivo), `bench/RESULTS.md`, `.github/workflows/ci.yml` |

Le regole operative che ne derivano sono quattro. Si lavora su un branch separato e si fondono solo directory nuove. I file caldi si leggono e non si scrivono. I risultati che richiedono modifiche al nucleo (un reproducer ridotto, un caso di diagnostica cattiva) si consegnano come note in una directory dedicata `handoff/` o come issue GitHub, che funzionano anche con la CI bloccata. Gli esiti attesi dei test si tengono in una directory propria con un proprio file di test, perché i messaggi d'errore cambiano spesso.

## La lista prioritizzata: P0, P1, P2

Le stime di sforzo sono inferenze dell'autore (giorni-agente per un primo risultato utilizzabile). Nessuna fonte riporta tempi di costruzione di strumenti simili per un linguaggio nuovo.

| ID | Lavoro | Dove | Rischio | Sforzo | Metrica chiave |
|---|---|---|---|---|---|
| P0-1 | PG-Eval, benchmark agentico con ablazioni | `evals/` | nessuno | 4-6 gg pilota | pass@1, compile rate, token/task |
| P0-2 | Language card ≤8 KB + llms.txt generati | `tools/card/`, `llms.txt`, `docs/CARD.md` | nessuno | 1-2 gg | delta pass@1 fra impostazioni (a) e (b) |
| P0-3 | MCP resources/prompts + `pg_lookup` | `src/mcp.rs`, `tests/mcp_ext.rs` | basso-medio | 2-4 gg | delta nell'ablazione leave-one-tool-out |
| P0-4 | Test differenziale fra backend + CI locale sostitutiva | `tools/difftest/`, `tools/localci/` | nessuno | 1-2 gg | divergenze trovate, latenza commit→rilevazione |
| P0-5 | Oracolo di soundness del verificatore | `tools/soundness/` | nessuno | 2-4 gg | 0 "proved" falsi su ≥10k casi |
| P1-1 | Generatore `pgsmith` + riduttore `pgreduce` | `tools/pgsmith/`, `tools/pgreduce/` | nessuno | 4-9 gg | bug unici trovati e ridotti |
| P1-2 | Corpus verificato stile MultiPL-T | `corpus/` | nessuno | 3-5 gg pipeline, poi continuo | n. di item verificati, guadagno code-RAG |
| P1-3 | Benchmark onesti estesi + perf CI su istruzioni | `bench/awfy/`, `bench/rc/`, `tools/perfci/` | basso | 3-5 gg | rapporto PG/C con IC95, regressioni >1-2% |
| P1-4 | Doc-test esterni di SPEC/PRELUDE/README | `tools/doctest/` | nessuno | 1 gg | % di blocchi che compilano |
| P1-5 | Controllo anti-vacuità dei contratti | `tools/proofaudit/` (+ `src/facts.rs`) | nessuno-basso | 2-3 gg | 100% dei cheat iniettati rilevati |
| P1-6 | Bozze dei file di fiducia (licenza esclusa) | `CHANGELOG.md`, `STABILITY.md`, `STATUS.md`, `SECURITY.md`, `GOVERNANCE.md` | nessuno | 1 gg | pronti per l'approvazione del proprietario |
| P1-7 | Skill bundle e `AGENTS.md` per i progetti | `skills/pg/`, template in `src/pkg.rs` | basso | 1 gg | uso in PG-Eval, impostazione (e) |
| P2-1 | Caso di studio di nicchia (kernel GNC/Float) | repo o directory `libs/gnc/` | nessuno | 2-4 settimane | % contratti Float dimostrati, tempo vs C |
| P2-2 | PG-Vericoding (porting di task Dafny) | `evals/vericoding/` | nessuno | 1 settimana | tasso di successo vs Dafny 82,2% |
| P2-3 | Wrapper bindgen per 5-10 librerie C + guida | `packages/`, `src/bindgen.rs` | basso | 1-2 settimane | wrapper con test verdi |
| P2-4 | Registry/playground pubblici + trusted publishing | `deploy/`, `Dockerfile`, `release.yml` | basso | 3-5 gg | istanza raggiungibile, pacchetti firmati |
| P2-5 | EMI e trasformazioni metamorfiche, fuzzing LLM | `tools/emi/` | nessuno | 2-3 gg | bug in RC/COW/uniqueness |
| P2-6 | Evidenze di certificazione (MISRA, ACSL, trace matrix) | `tools/misra/`, `tools/trace/` | nessuno | 1 settimana | deviazioni MISRA sul C emesso |
| P2-7 | Grammatica per constrained decoding | `tools/grammar/` | nessuno | 2-3 gg | accordo col parser su tutto il corpus |

### P0-1. PG-Eval: misurare se gli agenti scrivono PG corretto

**Cosa.** Una directory `evals/` con: task tradotti in PG da MultiPL-E HumanEval (154), MBPP (355) e McEval-Hard (227), più un sottoinsieme multi-file che usa contratti e capability; soluzioni di riferimento; un runner che pilota `pg mcp` come scatola nera; uno scoring automatico. Le impostazioni da confrontare sono sei: (a) diretto, (b) con language card, (c) con RAG su codice, (d) agente con solo `pg build`/`pg run`, (e) agente con tutti i tool MCP, (f) ablazioni leave-one-tool-out su diagnostiche con fix, lookup, query semantiche, `pg fix` e verificatore. Ogni task va eseguito sia in modalità T2C (dal testo) sia Python→PG. Lo split held-out resta privato, in un repository separato, perché tutto ciò che è pubblico finirà nel training futuro. Servono anche controlli anti-cheat: niente FFI o shell-out, oracoli esterni.

**Perché.** È l'unico modo di sapere se il lavoro dell'altra sessione sulle diagnostiche aiuta davvero, e quanto vale ogni strumento. Le ablazioni di ILA-agent mostrano scarti di 16-20 punti per strumento ([arXiv 2602.06976](https://arxiv.org/html/2602.06976)). Senza misura, la versione di PG dell'affermazione "AI-native" resta allo stesso livello di MoonBit, che rivendica compile rate "significativamente" migliori senza numeri ([MoonBit](https://www.moonbitlang.com/blog/ai-coding)), mentre l'unica misura indipendente su MoonBit dà circa 1% zero-shot su McEval-Hard ([arXiv 2606.16827](https://arxiv.org/html/2606.16827)). McEval-Hard discrimina molto meglio di HumanEval: MoonBit con o3-mini 5-shot fa 39,22 su HumanEval e 12,20 su McEval-Hard. Il confronto a parità di budget è obbligatorio, perché pass@k da solo sopravvaluta la repair ([Olausson](https://arxiv.org/abs/2306.09896)). Anche gli oracoli esterni lo sono: nell'esperimento sui motori di scacchi gli agenti sovrastimavano il proprio Elo di 200-1100 punti, e alcuni chiamavano librerie vietate ([arXiv 2606.13763](https://arxiv.org/html/2606.13763)).

**Dove e rischio.** In `evals/`, nuova. Rischio **nessuno**: usa solo `pg` e `pg mcp`.

**Sforzo.** Un pilota da circa 150 task con 3 campioni e 4 impostazioni richiede 4-6 giorni. La versione completa (736 task, 10 campioni a T=0,2) richiede settimane, soprattutto per correggere a mano i test tradotti: in 2606.16827 i test "needed major fixes". Il costo in token è rilevante e va deciso dal proprietario. Gli agenti di CangjieBench consumavano 34-36k token per task con iFlow CLI e fino a 221-248k con Qwen Code ([arXiv 2603.14501](https://arxiv.org/html/2603.14501)). Il pilota stimato (circa 1.800 run, metà agentiche) costa dell'ordine di decine di milioni di token. È una stima dell'autore.

**Misura del successo.** Pass@1 (media su 10 campioni), compile rate, la tassonomia dei fallimenti di CangjieBench in 7 classi (sintassi straniera, API/libreria, tipi/mutabilità, definizioni duplicate, eccezioni runtime, logica, timeout), token e chiamate a tool per task, pass@1 per 1k token, pass@1 sotto un budget di N iterazioni di repair contro il ricampionamento a parità di budget. Le significatività si calcolano con il test di McNemar e la correzione di Benjamini-Hochberg, con almeno due modelli, uno dei quali open ed economico. Il primo deliverable è una baseline datata, rieseguita a ogni tag.

### P0-2. Language card di al massimo 8 KB e llms.txt, generati e testati

**Cosa.** Uno script `tools/card/` genera tre artefatti. Il primo è `docs/CARD.md`: circa 2-3k token di sintassi per esempi, i 10-20 gotcha principali presi dai fallimenti di PG-Eval e dagli hint già presenti (per esempio `.len()` e non `.length`, commit `076efdc`; `let` contro `var`, E0310), tabelle "idioma Python/Rust → idioma PG" pensate come contrasto, e un indice dei simboli della stdlib con puntatori ai file locali. Gli altri due sono `llms.txt` (indice) e `llms-full.txt` (dump). La card si rigenera da SPEC e test, e ogni snippet viene compilato ed eseguito dallo script.

**Perché.** È la vittoria più economica misurata. Su CangjieBench un riferimento di 2.146 token porta GPT-5 da 4,8 a 50,4, con un costo di circa 3,3k token per task ([arXiv 2603.14501](https://arxiv.org/html/2603.14501)). Esempi e gotcha battono la prosa: 16,5% → 40,3% → 58,0% su PyLang ([arXiv 2605.15607](https://arxiv.org/html/2605.15607v2)). Un indice passivo da 8 KB batte le skill on-demand (100% contro 53-79%, dato di un vendor, [Vercel](https://vercel.com/blog/agents-md-outperforms-skills-in-our-agent-evals)). Oggi un agente che chiede la documentazione del linguaggio riceve invece circa 19k token di SPEC. Le tabelle di traduzione vanno presentate come contrasto perché tradurre da Python riga per riga danneggia la generazione solo-prompt: −19,5 punti per GPT-5, con il compile rate sceso dal 67,1% al 45,1%. Aiuta invece gli agenti, con +10,1 ([arXiv 2603.14501](https://arxiv.org/html/2603.14501)). Per llms.txt l'effetto sulla correttezza non è dimostrato, ma costa poco e riduce gli URL inventati (0,11 contro 1,42 indovinati sbagliati, dato secondario) ([glintbase](https://www.glintbase.dev/blog/what-the-llms-txt-evidence-says)).

**Dove e rischio.** `tools/card/`, `llms.txt`, `llms-full.txt` e `docs/CARD.md` sono tutti file nuovi. Rischio **nessuno** sul piano testuale. C'è un rischio di deriva, perché la SPEC (36 degli ultimi 60 commit) cambia di continuo, e lo si mitiga rigenerando la card e compilandone gli esempi a ogni tip. I link dal README passano all'altra sessione.

**Sforzo.** 1-2 giorni.

**Misura del successo.** Dimensione ≤8 KB. Il 100% degli snippet compila sul tip corrente. In PG-Eval, il guadagno dell'impostazione (b) su (a) e la quota di errori da "sintassi straniera" (su Cangjie era scesa dall'83,9% al 30,0%).

### P0-3. MCP con resources, prompts e un tool di lookup di firme e simboli

**Cosa.** Estensioni additive di `src/mcp.rs`:
- `resources/list` e `resources/read`, che servono la card, la SPEC per sezioni, PRELUDE ed ERRORS;
- `prompts/list`, con template del tipo "scrivi e verifica un programma PG";
- un nuovo tool `pg_lookup`, che restituisce firma, documentazione ed esempio di un simbolo della stdlib con corrispondenza fuzzy verso il nome reale più vicino, appoggiandosi a `pg query` e `pg doc` come sottoprocessi, cioè senza toccare il checker;
- un parametro `section` per `pg_doc`, così da non spedire 75 KB;
- `csv` e `cli` aggiunti all'elenco dei moduli documentati: `csv` funziona già ma non è elencato, `cli` non è né elencato né provato;
- un input `files` multi-file (oggi `source` accetta un solo file);
- un'opzione `response_format` concisa o dettagliata.

I test vanno in un nuovo `tests/mcp_ext.rs`, non in `tests/e2e.rs`.

**Perché.** TypeLookup vale **16,1 punti** nell'ablazione di ILA-agent ([arXiv 2602.06976](https://arxiv.org/html/2602.06976)), e l'allucinazione di API è il 34,6% dei fallimenti residui su Cangjie ([arXiv 2603.14501](https://arxiv.org/html/2603.14501)). Le linee guida di Anthropic sugli strumenti chiedono output paginato e troncato, un'opzione concisa (72 token contro 206 nell'esempio Slack) ed errori con esempi di input corretti ([Anthropic](https://www.anthropic.com/engineering/writing-tools-for-agents)). Oggi `resources/list` e `prompts/list` rispondono -32601.

**Dove e rischio.** `src/mcp.rs` (553 righe, 0 commit negli ultimi 60, ultimo il 2026-12-14 alle 01:18) e `tests/mcp_ext.rs`, nuovo. Rischio **basso, medio** se l'altra sessione torna sul fronte agent, che è nel suo mandato. Conviene avvisarla prima con una nota e tenere le aggiunte in un modulo nuovo (per esempio `src/mcp_ext.rs`), registrato in `mcp.rs` con poche righe. Va evitato `src/main.rs`: `pg mcp` è già nel dispatch.

**Sforzo.** 2-4 giorni.

**Misura del successo.** I probe su `resources/list` e `prompts/list` non devono più dare errori. In PG-Eval, il calo di pass@1 quando si toglie `pg_lookup` (atteso nell'ordine di 10-16 punti, stando a ILA, ma va misurato), meno token per task e meno errori di classe "API/libreria".

### P0-4. Test differenziale fra backend e CI locale sostitutiva

**Cosa.** `tools/difftest/` prende ogni `.pg` di `tests/`, `examples/` e `bench/` e lo compila via `pg emit-c` con tcc, gcc -O0/-O2, clang -O2 e -O2 -flto, WASI/wasmtime e gcc con `-fsanitize=undefined,address`. Poi confronta stdout, exit code e messaggio di trap. `tools/localci/` replica localmente il job Linux di `ci.yml` (WASI SDK, wasmtime, tcc, z3, `cargo test`, ASan) e gira su ogni nuovo tip del branch dell'altra sessione, senza modificare `ci.yml`. I casi divergenti finiscono, ridotti, in `tests/fuzz-regressions/` con un file di test proprio, e come nota in `handoff/`.

**Perché.** La CI è ferma dalle 00:08Z del 2026-12-14, e da allora circa 90 commit sono stati protetti solo dai `cargo test` locali dell'altra sessione. I job ASan, macOS e Windows non girano. Il test differenziale trasforma subito circa 230 programmi esistenti in un oracolo per i backend. Il sintomo classico di UB nel C emesso è che gcc -O2 e tcc divergono, ed è la prima cosa da cercare in un linguaggio che emette C e promette memory safety. Rustlantis ha trovato 22 bug in rustc con lo stesso schema ([ralfj.de](https://ralfj.de/blog/2024/11/25/rustlantis.html)).

**Dove e rischio.** Directory nuove. Rischio **nessuno**.

**Sforzo.** 1-2 giorni.

**Misura del successo.** Quota del corpus su cui tutti i backend concordano, numero di divergenze ridotte e consegnate, latenza fra un commit e la rilevazione di una regressione (obiettivo: meno di un'ora), stato verde o rosso del tip pubblicato a ogni run in `handoff/`.

### P0-5. Oracolo di soundness del verificatore e "proof audit"

**Cosa.** `tools/soundness/` genera contratti con verità nota per costruzione, inclusi contratti deliberatamente falsi, fatti di indice sugli array e postcondizioni Float con NaN, inf e -0.0. Verifica che `pg verify` non dichiari mai "proved" un contratto falso. Poi confronta una build ombra, con tutti i check attivi, con la release che rimuove i check dimostrati, su input fuzzati: se l'ombra va in trap dove la release ha tolto il check, il verificatore è unsound. Lo stesso strumento riesegue il port di LocateMe per confermare o smentire le affermazioni superate della nota di memoria, come i contratti Float, NaN in sort e Map, e min/max.

**Perché.** Dal commit `8332245` le build release saltano i check di bounds dimostrati. Una prova sbagliata diventa quindi un accesso fuori limite, cioè un buco di memory safety, proprio nell'area dove il verificatore è più attivo (Houdini `7cb0782`, bounds `8332245`, `41e8c24`). La regola del proprietario, "mai chiamare 'proved' ciò che è controllato a runtime", oggi è coperta da due test interni (`float_proofs_hold`, `proved_bounds_match_checked_builds`). Non c'è però un oracolo indipendente e su larga scala. XDsmith, anche su un sottoinsieme senza cicli, ha trovato 10 bug di verificatore in Dafny ([Amazon Science](https://cdn.amazon.science/d3/59/30251a9a487587b042c510007a33/testing-dafny-experience-paper.pdf)), e fuzz-d ne ha trovati altri 9 di soundness ([ICST'24](https://www.doc.ic.ac.uk/~afd/papers/2024/ICST.pdf)). V insegna che affermazioni di punta non ancora vere costano fiducia per anni ([V docs](https://docs.vlang.io/memory-management.html)).

**Dove e rischio.** `tools/soundness/`, nuova. Rischio **nessuno**. Se non esiste un flag per tenere tutti i check in release, la build ombra si approssima con la build debug e il flag si chiede all'altra sessione (vedi le note di consegna).

**Sforzo.** 2-4 giorni.

**Misura del successo.** Zero "proved" su contratti falsi su almeno 10k casi generati, zero trap nell'ombra dove la release ha rimosso un check, e un verdetto per ciascuna voce della nota LocateMe: confermata risolta, oppure ancora presente con un reproducer.

### P1-1. Generatore di programmi `pgsmith` e riduttore `pgreduce`

**Cosa.** `tools/pgsmith/` è un generatore type-directed nello stile di Csmith, YARPGen e Rustlantis. Produce programmi ben tipati, terminanti (cicli limitati, "fuel" sulla ricorsione) e deterministici, che finiscono stampando un checksum dei valori vivi. Copre aritmetica che va in trap in punti previsti, pattern COW (copia, mutazione, confronto), struct, generici per stressare la monomorfizzazione, e Float con NaN, inf e -0.0. Lo si collega a `difftest`. `tools/pgreduce/` è un delta debugger sull'AST, guidato da uno script di "interestingness" e appoggiato al parser di PG via CLI, con C-Vise o C-Reduce per i bug nel C emesso.

**Perché.** Csmith ha trovato più di 325 bug ([PLDI'11](https://www-old.cs.utah.edu/~regehr/papers/pldi11-preprint.pdf)), YARPGen più di 220 ([OOPSLA'20](https://users.cs.utah.edu/~regehr/yarpgen-oopsla20.pdf)), Rustlantis 22 in un compilatore molto testato. I generatori si saturano su compilatori già induriti ([Fuzz4All](https://arxiv.org/abs/2308.04748)), ma PG ha due giorni di vita, quindi la resa attesa è alta. Questa è un'inferenza. La riduzione è ciò che rende i bug consegnabili: Perses riduce in un tempo pari al 38-60% di C-Reduce ([Perses](https://web.cs.ucdavis.edu/%7Esu/publications/perses.pdf)).

**Dove e rischio.** Directory nuove. Rischio **nessuno**.

**Sforzo.** 3-7 giorni per il generatore, 1-2 per il riduttore.

**Misura del successo.** Bug unici trovati, ridotti sotto le ~30 righe e consegnati, copertura delle feature del linguaggio, e regressioni aggiunte in `tests/fuzz-regressions/`.

### P1-2. Corpus verificato dal compilatore, stile MultiPL-T

**Cosa.** `corpus/` è una pipeline in cui un agente con il server MCP di PG traduce soluzioni Python (problemi MBPP-like o Codeforces-like, specifiche Exercism, task Rosetta, esclusi i task di PG-Eval). Si tengono solo gli item che compilano, passano i test e passano `pg verify`, registrando quali contratti sono stati dimostrati. La decontaminazione avviene per nome di funzione e 8-gram. Il corpus alimenta il RAG su codice, gli esempi della card e, in futuro, un eventuale continued pre-training.

**Perché.** La traduzione filtrata da esecuzione ha raddoppiato MultiPL-E per Racket e OCaml ([MultiPL-T](https://arxiv.org/html/2308.09895v6)), e Bridge-Coder aggiunge +18,7 in media ([arXiv 2410.18957](https://arxiv.org/html/2410.18957)). Il RAG su codice batte il RAG su documentazione (33,9 contro 26,2 per GPT-5 su Cangjie, [arXiv 2603.14501](https://arxiv.org/html/2603.14501)). Il self-instruct nel linguaggio target produce dati scadenti. Va messo in conto un rendimento basso: PyLang ha tenuto solo il **30,4%** delle soluzioni generate ([arXiv 2605.15607](https://arxiv.org/html/2605.15607v2)). Il corpus va tenuto fuori da `examples/` perché il test `sources_are_formatted` (`tests/e2e.rs:154`) lo controllerebbe, legando la sessione core ai nostri file.

**Dove e rischio.** `corpus/`, nuova. Rischio **nessuno**. La pubblicazione richiede però una licenza, che è una decisione del proprietario.

**Sforzo.** 3-5 giorni per la pipeline, poi esecuzione continua con agenti.

**Misura del successo.** Numero di item verificati, con obiettivi indicativi di 500 e poi 2.000. Come scala di riferimento, il continued pre-training di Gleam e MoonBit ha usato 28,3M e 13,7M token ([arXiv 2606.16827](https://arxiv.org/html/2606.16827)). Altre misure: il guadagno dell'impostazione (c) di PG-Eval, e il tasso di item che rompono a ogni tag, che misura indirettamente la stabilità.

### P1-3. Benchmark onesti estesi e perf CI su conteggi di istruzioni

**Cosa.** Tre livelli di benchmark in directory nuove: `bench/awfy/` con i 14 benchmark di Are We Fast Yet portati in PG, C e Rust con le regole di struttura identica; `bench/rc/` con rbtree, **rbtree-ck** (variante con condivisione), deriv, nqueens, cfold e binarytrees; due o tre benchmark applicativi (JSON round-trip, costruzione di stringhe, formattazione Float). `tools/perfci/` compila base e head nello stesso job, li esegue sotto Cachegrind con input ridotti e segnala regressioni di istruzioni superiori all'1-2%. Registra anche tempo di compilazione con tcc e gcc, dimensione del binario e RSS di picco. I risultati vanno in un file proprio (`bench/EXTENDED.md`), mai in `bench/RESULTS.md`. Una checklist di onestà accompagna ogni numero: checksum identico, mediana con IC su almeno 10 run, layout randomizzati, benchmark dove PG ci si aspetta perda, versioni e flag pubblicati. C'è anche un wrapper PGO in `tools/pgo/`, riportato a parte e mai come headline.

**Perché.** Dieci micro-benchmark non bastano per "veloce come C": il Benchmarks Game non isola la qualità del compilatore ([AWFY, DLS 2016](https://stefan-marr.de/papers/dls-marr-et-al-cross-language-compiler-benchmarking-are-we-fast-yet/)). I risultati attuali sotto 1x (sort 0,65x, binarytrees 0,75x, fib 0,07x) vanno controllati, perché possono nascondere eliminazione di codice morto o una baseline C ingiusta. Rbtree favorisce l'RC, e Perceus ha aggiunto rbtree-ck apposta per bilanciarlo. Lo stesso lavoro mostra che la reuse può alzare la memoria di picco: su cfold la build "no-opt" usava l'11% di memoria in meno ([Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf)). Sui runner condivisi solo i conteggi di istruzioni sono abbastanza stabili per fare da gate ([pythonspeed](https://pythonspeed.com/articles/consistent-benchmarking-in-ci); [CodSpeed](https://codspeed.io/blog/benchmarks-in-ci-without-noise)).

**Dove e rischio.** Le directory `bench/<lang>/` sono fredde, quelle nuove non hanno rischi. Il rischio complessivo è **basso**, purché non si tocchino `bench/RESULTS.md` e la tabella del README, che rigenera l'altra sessione.

**Sforzo.** 3-5 giorni.

**Misura del successo.** Almeno 20 benchmark con media geometrica PG/C e IC95, un elenco ordinato dei benchmark dove PG perde di più (consegnato all'altra sessione), e le regressioni oltre l'1-2% di istruzioni segnalate entro un ciclo.

### P1-4. Doc-test esterni della documentazione

**Cosa.** `tools/doctest/` estrae ogni blocco di codice PG da SPEC, PRELUDE, README, AGENTS e card, lo compila, lo esegue quando possibile, e scrive un rapporto in `handoff/` senza modificare i documenti.

**Perché.** Esempi non testati in un linguaggio nuovo diventano allucinazioni dei modelli. È un'inferenza, ma coerente con PyLang, dove gli snippet valgono più della prosa ([arXiv 2605.15607](https://arxiv.org/html/2605.15607v2)). La SPEC cambia in 36 degli ultimi 60 commit, quindi la deriva degli esempi è probabile.

**Dove e rischio.** Directory nuova, legge soltanto i file caldi. Rischio **nessuno**.

**Sforzo.** 1 giorno.

**Misura del successo.** Percentuale di blocchi che compilano, con obiettivo 100% per quelli marcati come eseguibili, e tempo medio prima che un blocco rotto venga corretto dall'altra sessione.

### P1-5. Controllo anti-vacuità dei contratti ("proof honesty")

**Cosa.** `tools/proofaudit/` usa `pg facts` e `pg facts --compare` per segnalare funzioni pubbliche senza `ensures`, postcondizioni implicate da `true`, contratti soddisfatti solo da codice irraggiungibile, eventuali escape `assume`/`trust`, e contratti indeboliti rispetto alla baseline git. Aggiunge un mutation testing della forza delle specifiche: si mutano le implementazioni e si controlla che i contratti rifiutino i mutanti.

**Perché.** Senza la fase di critica, AlphaVerus ha imparato a ingannare il verificatore con `assume(false)` ([arXiv 2412.06176](https://arxiv.org/pdf/2412.06176)). Circa il 9% delle specifiche del benchmark Vericoding era troppo debole ([OpenReview](https://openreview.net/forum?id=Zgh5kpGAm8&noteId=sdruIbAtDy)). "Verified but Vacuous" elenca esattamente queste superfici di attacco ([arXiv 2611.05590](https://arxiv.org/pdf/2611.05590)). Per un linguaggio AI-native i contratti aiutano solo se la toolchain impedisce all'agente di barare.

**Dove e rischio.** Directory nuova. Rischio **nessuno**, oppure **basso** se servono campi in più in `src/facts.rs`, che è freddo.

**Sforzo.** 2-3 giorni.

**Misura del successo.** 100% dei cheat iniettati rilevati, tasso di falsi positivi sul corpus sotto il 5% (soglia proposta dall'autore), e l'uso del controllo come gate in PG-Eval e PG-Vericoding.

### P1-6. Bozze dei file di fiducia

**Cosa.** Bozze di `CHANGELOG.md` (generato dai commit con `tools/changelog/`), `STABILITY.md` (che cosa è stabile, che cosa può rompersi, come vengono annunciate le rotture, ed eventualmente un campo `pg = "0.x"` nel manifest alla maniera del GODEBUG di Go), `STATUS.md` (che cosa è dimostrato, che cosa è controllato a runtime, bug noti), `SECURITY.md` e `GOVERNANCE.md` (proprietario umano, ruolo degli agenti). Restano bozze finché il proprietario non decide.

**Perché.** Il contratto di stabilità ha preceduto l'ecosistema sia in Rust sia in Go ([Rust 1.0](https://blog.rust-lang.org/2015/05/15/Rust-1.0/); [Go compat](https://go.dev/blog/compat)). Gleam v1 ha delimitato con precisione cosa fosse stabile ([Gleam v1](https://gleam.run/news/gleam-version-1/)). Il "bus factor uno" è citato come ostacolo all'adozione di Nim, con fonti aneddotiche ([r/nim](https://redlib.hbubli.cc/r/nim/comments/1i2z942/why_nim_is_not_popular)). Oggi PG fallisce la prima domanda di un valutatore: c'è una release taggata con changelog e politica?

**Dove e rischio.** File nuovi alla radice. Rischio **nessuno**. I link dal README passano all'altra sessione.

**Sforzo.** 1 giorno.

**Misura del successo.** Bozze approvate dal proprietario, e il primo tag con release scaricabile da `install.sh`.

### P1-7. Skill bundle e AGENTS.md nei progetti generati

**Cosa.** Un `skills/pg/SKILL.md` versionato insieme al compilatore, che contiene la card e il loop di `docs/AGENTS.md`. Inoltre `pg new` dovrebbe generare un `AGENTS.md` con la card, tramite il template in `src/pkg.rs`.

**Perché.** Mojo distribuisce skill ufficiali ([Modular](https://modular.com/blog/modular-26-5-mojo-1-0-is-here)) e Zero serve skill allineate alla versione installata ([ddewhurst](https://ddewhurst.com/blog/zero-vercel-labs-agent-readable-programming-language/)). L'evidenza Vercel, però, favorisce l'indice passivo, quindi la skill è un formato di confezionamento e non il meccanismo principale.

**Dove e rischio.** Directory nuova più una modifica additiva a `src/pkg.rs`, che è freddo. Rischio **basso**.

**Sforzo.** 1 giorno.

**Misura del successo.** Confronto in PG-Eval fra AGENTS.md passivo e skill on-demand.

### P2-1. Caso di studio di nicchia: kernel numerici e di sicurezza con Float dimostrati

**Cosa.** Una libreria `libs/gnc/` (o un repository separato) con tipi vettore, quaternione e matrice dotati di contratti, `sqrt`/`atan2`/`sin`/`cos` con `ensures` su range ed errore in ulp (validati contro MPFR), e un passo iterativo limitato con prova di assenza di NaN. Servono poi due casi di studio: il kernel CPA e di geometria di LocateMe, e un kernel di guida a convessificazione lossless, confrontati con C e Rust scritti a mano e con lo sforzo che richiederebbero SPARK o Frama-C+Gappa. Che questo sia il dominio del proprietario risulta dalle note di memoria (port di LocateMe del 2026-12-13, articolo LCvx).

**Perché.** Nessun linguaggio integra bound sound sugli errori floating-point nei contratti. SPARK lascia fuori le funzioni trascendenti ([arXiv 2207.00921](https://arxiv.org/html/2207.00921)), e il supporto di Frama-C agli errori di arrotondamento, che passa da Gappa, è descritto come "limitato" ([arXiv 2509.04936](https://arxiv.org/pdf/2509.04936)). L'adozione dei linguaggi verificati è sempre arrivata da un'unica applicazione di punta in un sistema ad alta posta: HACL* in Firefox e Linux, EverParse in Windows, Astrée sull'A340 ([arXiv 2102.01644](https://arxiv.org/pdf/2102.01644v3.pdf); [Delmas et al.](https://www.di.ens.fr/~delmas/papers/safecomp07.pdf)). Zig ha seguito lo stesso schema con Bun, TigerBeetle e Ghostty ([Ziggit](https://ziggit.dev/t/terminal-emulator-ghostty-1-0-released/7533)).

**Dove e rischio.** Codice nuovo. Rischio **nessuno**. Se emergono lacune nella stdlib Float, si passano come nota perché la prelude è calda.

**Sforzo.** 2-4 settimane.

**Misura del successo.** Percentuale di contratti Float dimostrati contro quelli lasciati a runtime, tempo di esecuzione contro C e Rust, bit-identità con l'implementazione di riferimento. Dipende dalla scelta della nicchia, che spetta al proprietario.

### P2-2. PG-Vericoding

**Cosa.** Il porting di un sottoinsieme di circa 200 task Dafny del benchmark Vericoding in `evals/vericoding/`, per misurare quante volte un agente produce PG verificato, con il controllo anti-vacuità (P1-5) come gate.

**Perché.** Il successo dei modelli è l'82,2% su Dafny (unione dei modelli), il 44,3% su Verus e il 26,8% su Lean ([arXiv 2509.22908](https://arxiv.org/pdf/2509.22908)). Una sintassi simile a quella vista in addestramento conta più della potenza logica, e su AlgoVeri i numeri sono molto più bassi (Dafny 40,3%) ([arXiv 2602.09464](https://arxiv.org/html/2602.09464v2)). Non esiste uno studio controllato su agenti che scrivono codice con o senza contratti: PG potrebbe pubblicarne uno.

**Dove e rischio.** Directory nuova. Rischio **nessuno**.

**Sforzo.** 1 settimana.

**Misura del successo.** Tasso di successo per modello, confrontabile con Dafny, e quota di soluzioni scartate dal gate anti-vacuità.

### P2-3. Interoperabilità C come porta d'ingresso

**Cosa.** Wrapper `pg bindgen` per 5-10 librerie C (zlib, sqlite3, libcurl, raylib e altre), pubblicati come pacchetti first-party in `packages/`, più una guida "usare PG dentro un progetto C" (C emesso vendorizzabile, integrazione con Make, CMake e Meson).

**Perché.** Zig ha ottenuto uso industriale prima della 1.0 grazie a `zig cc`, come mostra il toolchain ermetico di Uber ([uber/hermetic_cc_toolchain](https://Github.com/uber/hermetic_cc_toolchain)). Gleam è partito ereditando l'ecosistema Hex ([Gleam v1](https://gleam.run/news/gleam-version-1/)). Per PG l'ecosistema ospite è C.

**Dove e rischio.** `packages/` è nuova, mentre `src/bindgen.rs` è freddo (toccato una volta sola). Rischio **basso**.

**Sforzo.** 1-2 settimane.

**Misura del successo.** Wrapper con test verdi su Linux, bug di bindgen consegnati, e la guida eseguita da zero da un agente.

### P2-4. Registry e playground pubblici, con trusted publishing

**Cosa.** Deploy dei server già pronti (DESIGN, "Still open" punto 5), pubblicazione solo da CI via OIDC con firme Sigstore keyless, yank e advisory.

**Perché.** Nel 2025 il trusted publishing è diventato la norma su PyPI, npm e crates.io ([PyPI](https://blog.pypi.org/posts/2024-11-14-pypi-now-supports-digital-attestations/); [socket.dev](https://socket.dev/blog/npm-trusted-publishing)). Il modello solo-hash di Zig è criticato perché non ha revoca ([nesbitt.io](https://nesbitt.io/2026/01/29/zig-and-the-mxn-supply-chain-problem)).

**Dove e rischio.** `deploy/`, `Dockerfile`, `release.yml`, `src/registry.rs` e `src/regserver.rs`, tutti freddi. Rischio **basso**. Richiede le decisioni del proprietario su hosting, dominio e visibilità.

**Sforzo.** 3-5 giorni.

**Misura del successo.** Istanza raggiungibile, almeno un pacchetto firmato e scaricato, e un link "esegui nel playground" su ogni esempio della card.

### P2-5. EMI, trasformazioni metamorfiche e fuzzing guidato da LLM

**Cosa.** `tools/emi/` cancella e inserisce blocchi morti guidandosi con il profilo, e applica trasformazioni che non devono cambiare l'output: `let tmp = x`, passaggio per funzioni identità, generico contro copia specializzata. Si aggiungono prompt in stile WhiteFox sui passi di uniqueness, COW ed eliminazione dei check.

**Perché.** EMI/Orion ha prodotto 147 bug confermati senza bisogno di una semantica di riferimento ([MSR](https://www.microsoft.com/en-us/research/publication/compiler-validation-via-equivalence-modulo-inputs/)). WhiteFox ha trovato 101 bug in compilatori di deep learning ([arXiv 2310.15991](https://arxiv.org/abs/2310.15991v3)). Le trasformazioni metamorfiche colpiscono proprio RC e COW, dove PG fa ottimizzazioni aggressive (13 degli ultimi 60 commit sono di performance).

**Dove e rischio.** Directory nuova. Rischio **nessuno**.

**Sforzo.** 2-3 giorni.

**Misura del successo.** Bug unici nelle passate RC, COW e uniqueness.

### P2-6. Evidenze di certificazione sul C emesso

**Cosa.** `tools/misra/` esegue cppcheck-misra sul C emesso. Un emettitore separato produce ACSL dai contratti per Frama-C/WP sul C generato, sull'esempio della translation validation di CopilotVerifier. Si aggiungono una trace matrix requisito → contratto → prova o test → funzione C, e un rapporto `-fstack-usage`.

**Perché.** La via "verificare il C generato" evita di dover qualificare `pg` a TQL-1. Copilot, un piccolo eDSL che genera C99 per i monitor NASA, è il precedente più vicino ([arXiv 2209.14030](https://arxiv.org/pdf/2209.14030.pdf); [NTRS](https://ntrs.nasa.gov/citations/20220000049)). Le affermazioni di qualificazione di SCADE KCG vengono dal vendor ([Ansys](https://ansys.com/products/embedded-software/ansys-scade-suite/scade-suite-capabilities)).

**Dove e rischio.** Directory nuove. Rischio **nessuno**.

**Sforzo.** 1 settimana.

**Misura del successo.** Numero di deviazioni MISRA, con motivazione per ciascuna. Ha senso solo se la nicchia scelta è aerospazio o embedded.

### P2-7. Grammatica per constrained decoding

**Cosa.** Una grammatica GBNF o Lark in `tools/grammar/`, verificata contro il parser reale su tutto il corpus.

**Perché.** Il decoding vincolato dai tipi per TypeScript "riduce gli errori di compilazione di più della metà" ([arXiv 2504.09246](https://arxiv.org/abs/2504.09246), PLDI'25). Gli agenti che usano API di modelli frontier spesso non possono però imporre una grammatica: questa è un'inferenza, e per questo l'item è P2.

**Dove e rischio.** Directory nuova. Rischio **nessuno**, con rischio di deriva rispetto a `src/parser.rs`, che è tiepido.

**Sforzo.** 2-3 giorni.

**Misura del successo.** 100% di accordo col parser sul corpus, e il guadagno di compile rate con un modello open che accetta grammatiche.

**Cose da non fare ora.** Allargare la stdlib in modo generico (Gleam lo ha rifiutato esplicitamente, [Gleam survey](https://gleam.run/news/developer-survey-2024-results)). Seminare pacchetti scritti da agenti senza utenti. Etichettare 1.0 prima di aver mantenuto alcuni 0.x senza rotture non annunciate. Fare fine-tuning di un modello: aiuta soprattutto i modelli piccoli e può peggiorare quelli grandi, come mostra −5 punti su R per DeepSeek-Coder 33B ([arXiv 2501.19085](https://arxiv.org/html/2501.19085)). Lanciare su HN prima che P0 e P1 siano fatti, perché la prima impressione non si rifà.

## Decisioni che spettano solo al proprietario

**CI GitHub bloccata dal billing.** Dal 2026-12-14T00:08:16Z ogni run fallisce in 1-2 s con "recent account payments have failed or your spending limit needs to be increased". Le strade sono tre: sistemare il metodo di pagamento o il limite di spesa; registrare un runner self-hosted, che farebbe da base anche per un gate wall-clock su hardware fisso; rendere pubblico il repository. Che i repository pubblici abbiano minuti gratuiti sui runner standard è una conoscenza di background, non verificata in queste note. Nel frattempo P0-4 sostituisce solo in parte la CI: copre Linux, non macOS e Windows.

**Licenza.** `license: null` e nessun file LICENSE. Senza licenza nessuno può legalmente riusare il codice, e soprattutto il corpus (P1-2) non può svolgere il suo ruolo di dati di addestramento futuri, che richiede una licenza permissiva. Servono due scelte: una per il compilatore (per esempio MIT/Apache-2.0 come Rust) e una per corpus e documentazione (per esempio CC-BY o CC0). Va anche deciso se il set held-out di PG-Eval resta privato in un repository separato. L'autore lo raccomanda.

**Tag, branch e politica di stabilità.** Non ci sono tag, il branch di default è `claude/funny-dirac-zu5dke`, `release.yml` (che parte sui tag `v*`) non è mai girato e gli script di installazione non hanno release da scaricare. Le decisioni sono: creare `main`, tagliare `v0.5.0` (la versione di `Cargo.toml`), scegliere una cadenza (per esempio ogni 2-4 settimane) e approvare `STABILITY.md`. Zig sopravvive alle rotture perché i suoi utenti fissano una versione ([nesbitt.io](https://nesbitt.io/2026/07/09/unboxed-zig.html)). Senza tag, PG non permette nemmeno questo. La stabilità conta anche per l'IA: ogni cambio di sintassi invalida card, skill e corpus, e Modular lo cita fra i motivi del congelamento di Mojo 1.0 ([Modular](https://modular.com/blog/translating-to-mojo-via-ai-agents)).

**Repository pubblico o privato.** A favore del pubblico ci sono l'ingresso del codice nei dati di addestramento futuri (la cura di lungo periodo per lo stato "no-resource"), feedback esterno e probabilmente CI gratuita. Contro ci sono la prima impressione, il rischio di credibilità alla V se le affermazioni ("memory-safe", "proved", "veloce come C") non sono ancora coperte da evidenze, e la percezione di un progetto scritto quasi solo da agenti. Su quest'ultimo punto non esiste evidenza in nessuna direzione. La raccomandazione dell'autore è di aprire dopo P0 più licenza, tag e `STATUS.md`, tenendo privati il set held-out e i risultati grezzi delle ablazioni.

**Scelta della nicchia.** Le opzioni ricavate dalle note sono quattro, in ordine di adattamento. (1) **Kernel numerici GNC e di sicurezza con Float dimostrati**: è il dominio del proprietario secondo la memoria, ha la concorrenza più debole (SPARK senza trascendenti, Frama-C+Gappa laborioso, Lean e Dafny senza prove FP) e domini a bassa certificazione dove l'evidenza basta, come alianti, CubeSat, droni e GNC di ricerca. (2) **Monitor runtime** per software di volo, in concorrenza con Copilot e R2U2. (3) **Parser di telemetria** (CCSDS, MAVLink); che questa nicchia sia scoperta è un'inferenza non verificata. (4) **Linguaggio general-purpose AI-native**, in concorrenza diretta con MoonBit, Mojo e Zero, dove l'unica differenziazione credibile è PG-Eval. La crittografia va evitata (HACL* e fiat-crypto sono già in produzione) e così gli smart contract, che sono fuori bersaglio. La nicchia decide P2-1, P2-6 e la composizione di PG-Eval.

**Altre decisioni collegate.** Il budget in token per PG-Eval (vedi P0-1). Se esporre o no una build "checks-off" solo per misura, alla maniera di `-d:danger` di Nim ([Nim](https://nim-lang.org/docs/nimc.html)): è utile a mostrare onestamente il costo della sicurezza, ma rischia di diventare un modo d'uso. Infine hosting e dominio per registry e playground pubblici.

## Note da consegnare all'altra sessione invece di lavorarci in parallelo

Queste voci richiedono modifiche a file caldi. Conviene consegnarle come note in `handoff/` o come issue, ciascuna con il reproducer o il dato che la motiva.

**Correttezza.** Ogni divergenza fra backend (P0-4), bug del generatore (P1-1) o "proved" falso (P0-5) va consegnato con un reproducer ridotto e un test pronto in `tests/fuzz-regressions/`; il fix nel checker, nel codegen, nel runtime o in `src/verify.rs` resta all'altra sessione. Va consegnato anche l'esito del ricontrollo delle voci LocateMe della nota di memoria.

**Diagnostiche guidate da PG-Eval.** Si passa all'altra sessione la tassonomia dei fallimenti con le frequenze, e si propongono quattro cose basate sull'evidenza. La prima: ogni diagnostica dovrebbe riportare tipo atteso contro tipo effettivo, il simbolo valido più vicino con la sua firma (l'allucinazione di API è il 34,6% dei fallimenti residui) e un esempio minimo corretto. La seconda: un'etichetta di sicurezza su ogni fix, sul modello di `fixSafety` di Zero (`format-only`, `behavior-preserving`, `local-edit`, `api-changing`, `requires-human-review`), da `src/diag.rs`, che è tiepido. La terza: un'estensione di `pg fix` per riscrivere gli idiomi stranieri più frequenti misurati (`for x in`, `let mut`, `===`, `fn ->`), che prosegue il lavoro di `076efdc` e `8f32c19`; su Cangjie la sintassi straniera era l'83,9% dei fallimenti. La quarta: nuovi codici d'errore richiedono di modificare `docs/ERRORS.md`, che è compilato in `pg explain`.

**Flag di compilazione che servono agli strumenti di test.** Un flag che tenga tutti i check in release (`--keep-proved-checks`), per la build ombra di P0-5. Una build di sola misura senza check, se il proprietario la approva. Un runtime contatore (`PG_RC_STATS`: inc, dec, copie COW, allocazioni) in `runtime/pg_runtime.h`, che renderebbe deterministico il costo dell'RC in perf CI. Direttive `#line` nel C emesso in debug, che servono a sanitizer, `perf`, gcov per EMI e anche al profiler. Semantica IEEE fissata e documentata (`-ffp-contract=off`, niente fast-math), requisito per la nicchia GNC.

**Ipotesi di performance da verificare con i dati di P1-3.** Sieve, a 1,66x, è il caso peggiore. Fra le ipotesi, dalla letteratura e dalla conoscenza generale dei compilatori C, da verificare: `restrict` sui puntatori ad array unici o presi in prestito, con il fuzzer pronto a testare aliasing; unità di traduzione singola o `-flto` per le release; RC non atomico di default con un flag per i valori condivisi (in Perceus l'RC atomico ovunque costava dal 5% al 59%, [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf)); borrow inferiti sui parametri e reuse in-place, secondo l'ordine di Lean, Nim e Perceus. Prima di pubblicare, conviene ricontrollare l'equità di sort (0,65x) e binarytrees (0,75x).

**Documentazione e registrazioni.** Link dal README e dalla SPEC a `llms.txt`, alla card, a `STABILITY.md` e a `STATUS.md`. I blocchi rotti trovati da P1-4 vanno corretti nella SPEC. Eventuali sottocomandi nuovi (`pg card`, `pg skills`) vanno aggiunti al dispatch di `src/main.rs`. Metadati della stdlib su allocazione, errori e capability vanno nella prelude (Zero li espone per ogni modulo). L'eventuale integrazione dei nuovi job (difftest, perfci) va in `.github/workflows/ci.yml` quando la CI tornerà attiva. L'altra sessione va infine avvisata prima di toccare `src/mcp.rs`.

## Qualità delle evidenze e incertezze

Le evidenze più solide sono articoli peer-reviewed o accettati (Olausson, ICLR 2024; CangjieBench, ESEM 2026; 2606.16827, IEEE TSE; Perceus, PLDI 2021; Csmith, YARPGen ed EMI; Mytkowicz, ASPLOS 2009). Molti risultati del 2026 sono preprint arXiv non ancora revisionati (ILA-agent, PyLang, AlgoVeri, "Verified but Vacuous"). Sono **affermazioni di vendor**: il 100% di Vercel (senza dimensione del campione né varianza), il campionatore di MoonBit (senza numeri), le skill di Mojo (5 casi su 5, senza baseline), le qualificazioni di SCADE e AdaCore, i benchmark Context7 di Upstash. Sono **aneddoti**: il test ZK su Context7 e i thread su Nim e Swift. Il presunto 98,7% di test passati nella riscrittura di Bun in Zero **non è verificato**, e il README attuale di Zero descrive un modello diverso da quello raccontato da InfoQ ad agosto. Sono **inferenze dell'autore**: tutte le stime di sforzo, la stima dei token per PG-Eval, la resa attesa del fuzzing su un compilatore giovane, la scoperta della nicchia telemetria, e i benefici di `restrict`, LTO e PGO, per cui le note non hanno fonti quantitative.

Restano tre incertezze principali. Nessuno ha misurato come si comportano oggi gli agenti su PG, ed è per questo che PG-Eval è P0-1: potrebbe rovesciare l'ordine degli altri item. Nessuno studio confronta diagnostiche JSON con fix e diagnostiche testuali a parità di linguaggio, ed è un esperimento che PG può pubblicare per primo. Infine "freddo" significa "non modificato di recente", non "non verrà toccato": la mappa dei conflitti è una fotografia delle 07:00 UTC del 2026-12-14, e `cargo test` non è stato eseguito sul tip, che era 7 commit avanti rispetto al checkout locale.

## Conclusione

La lezione centrale è che per un linguaggio senza dati di addestramento ciò che conta è l'ambiente attorno al compilatore: contesto compatto basato su esempi, strumenti di lookup e verifica, feedback di qualità. Lo mostrano numeri che vanno da 4,8 a 66,9 punti. PG ha già quasi tutti gli ingredienti, compreso un verificatore che nessun concorrente AI-native possiede, ma non li misura e non li confeziona per gli agenti. È anche un vantaggio organizzativo: quasi tutto il lavoro a maggior leva si fa in directory nuove, senza competere con l'altra sessione, e anzi le fornisce gli strumenti per sapere se le sue diagnostiche e le sue ottimizzazioni funzionano.

La seconda conseguenza riguarda il rischio. Da quando le release eliminano i check dimostrati, un difetto del verificatore diventa un difetto di memory safety, e senza CI nessuno lo intercetterebbe. L'oracolo di soundness e il test differenziale proteggono quindi la credibilità di ogni affermazione futura su PG, più di quanto ne migliorino la qualità tecnica. Il passo che sblocca tutto il resto non è tecnico: licenza, tag e CI sono decisioni da pochi minuti che oggi impediscono a PG di essere installato, citato e messo nei dati di addestramento dei modelli.
