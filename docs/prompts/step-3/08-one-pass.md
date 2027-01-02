# Prompt 8: One pass for the first question

A server that was just started gets one question about a file of 1 GB:
where are the longest gaps. Today that costs two passes. The store builds
the index in 0.53 seconds, and then `find_gaps` walks every record again.
One command is one process, so on the command line every question is the
first one. Let the pass that builds the index hand its records to the
question too, so that the first answer costs one pass. The limit of the
step is 0.82 seconds for a command on that file.

Read these first, and take the decisions from them:

- `docs/prompts/step-3/README.md`: "Before you start", "Six changes to the
  plan's first outline" and the table "The first question and the index".
  Those are the choices. This prompt is the procedure.
- `docs/architecture.md`: "The index", "Files that change" and
  "Concurrency".
- `docs/scan-benchmark.md`: "The pass of step 2".

Then read in `core/src/`: `store.rs`, `index.rs` and `pass.rs`, the walk
of prompt 3, and the three questions with their collectors: `find_gaps`,
`gap_stats` and `timeline`.

Where this prompt and the README table disagree, stop and report it.

## The rider

The store gets a second way in. It does what the first one does, and it
takes a rider: something that sees lines as the visitor of a pass sees
them. It returns the index, and whether the rider saw the whole file.

- **The rider rode** when the call built the index with one pass from
  line 1, and that pass is the one whose index is returned. The rider then
  saw every line of it, in order, beside the visitor that builds the
  index.
- **The rider did not ride** in every other case of the README table: the
  index was there, the file only grew and the pass went on from the old
  end, a syslog file needed its second pass, or this caller waited for
  the pass of another one. The rider then saw nothing, or lines with
  times that do not count. The caller throws it away and starts a new one.
- **The index is the same** with a rider and without one: the same
  checkpoints and totals, and the same bytes read.
- **The rider is a generic parameter,** not a boxed function. The way in
  without a rider stays, and costs what it costs today.
- **A pass that is stopped** keeps nothing, as before.

## The three questions

`find_gaps`, `gap_stats` and `timeline` ride when they are asked with no
`from` and no `to`. Each does this:

1. Make the collector, and wrap it in what turns the lines of a pass into
   records with a clock and a gap. Prompt 3 kept that apart from the
   function that opens the file.
2. Ask the store for the index, with the collector as the rider.
3. When it rode: the collector has seen every record of the file. The
   interval of the result is the whole file, from the totals of the index.
4. When it did not: make a new collector, and walk as before.

With a `from` or a `to`, a question asks for the index first and walks
then, as before. `find_time` and `read_time_range` do not change.

What the collectors must not need before the pass:

- **The format** comes with the lines: the pass knows it.
- **Whether the times have a zone,** the year of a syslog file, the first
  and the last time: all of that is in the index, and the index is there
  when the result is written.
- **The bucket width** of a timeline is chosen at the end. Prompt 7 built
  its collector for this.

The answer of a question must not depend on whether it rode. Not in one
byte of its JSON.

## Tests

The store:

- **A rider on a new file** sees every line once, in order, with the
  records and the times of a pass of its own. The call says that it rode.
- **A second call for the same file:** the rider sees nothing, and the
  call says that it did not ride.
- **A file that grew:** it did not ride.
- **A file that was replaced:** it rode, on the pass over the new file.
- **A syslog file with one pass:** `syslog.log` with the year 2026. It
  rode, and the times the rider saw are those of the index.
- **A syslog file with two passes:** `syslog-newyear.log` with the year
  2027. Its first pass starts in 2027 and ends in 2028, so a second one
  runs. It did not ride.
- **Eight threads** ask for one new file at once, each with a rider. One
  pass ran, exactly one rider rode, and all eight got the same index.
- **A stopped pass:** the stop error, nothing kept. The next call builds
  the index, and its rider rides.
- **The index with a rider** equals the index without one, in every
  field, for every file of `testdata/` with a family and for a generated
  log of 4 MB.
- **A file with no format:** the rider rode and saw lines and no record.
  The questions then return their error for a file without timestamps.

The questions, for every file of `testdata/` with a family and for a
generated log of 4 MB, and for each of the three:

- **The same JSON both ways.** Ask in a new store, so that the question
  rides. Ask again in the same store, so that it walks. The two results
  are equal, and so are their JSON texts. Syslog files are asked with the
  year of their facts: `syslog.log` rides, and `syslog-newyear.log` needs
  its second pass and walks.
- **It rode.** In a new store, a question with no interval reads the
  bytes of the file once: the bytes read of the index, and no walk after
  it. Count the reads of the walk in a way that a test can see.
- **With an interval it does not ride,** and answers as before.
- **A file that grows between two questions:** the second answer has the
  new records.
- **A named bucket that gives too many buckets** is the same error both
  ways.

## The speed

One test that is ignored by default. On `target/bench/gen-1gb.log`, five
times each, every time in a new store:

- the index alone, as the test of step 2 measures it,
- `find_gaps`, `gap_stats` and `timeline` with no interval,
- `gap_stats` with a `from` that is the first time of the file, so that it
  does not ride.

It prints the seconds of each run, and compares each answer with
`gen-1gb.log.facts.json`. It skips with a message when the file is not
there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

The limit of the step is 0.82 seconds at the median for each of the three
that ride. The index alone takes 0.53. Report all five numbers. The one
that does not ride is over the limit, and that is known: say by how much.
If one that rides is over 0.75 seconds, say where the time goes before
changing anything.

The index alone must not get slower by this prompt. Run its test of step 2
before and after, and report both medians.

## Rules

- `core` gains no dependency.
- No thread is started. The pass stays one thread.
- No question changes its options or its result.
- No command line. That is prompt 9.
- Nothing under `app/`, `testgen/` or `spikes/` changes.
- Do not commit.

## Verify before finishing

Run each of these and report the actual output:

```powershell
cargo fmt --all --check
```

```powershell
cargo clippy --workspace --all-targets --locked -- -D warnings
```

```powershell
cargo test --workspace --locked
```

Then confirm the tests can fail, restoring the code after each:

1. Say that the rider rode after the second pass of a syslog file, and
   see "the same JSON both ways" fail.
2. Say that the rider rode for a file that only grew, and see the test of
   the growing file fail.
3. Let a question walk after it rode, and see the test "it rode" fail.

## Report back

- The public items this prompt added to `core`, each with its one-line
  doc comment.
- The five medians on the 1 GB file, and the two medians of the index
  alone.
- How a waiting caller learns that it did not ride.
- Anything that a collector needed before the pass and did not have.
- Anything you had to decide that the README table did not settle.
