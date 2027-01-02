# Prompt 6: Gap statistics

"How long do records usually take?" needs every gap of the file, and a
file of 1 GB has twelve million of them. acacia-log answered from every
1,000th line, so its percentiles described the samples and not the
records. Build `gap_stats` in the core: the count, the minimum, the
maximum and the mean are exact, the percentiles come from a histogram and
say how far off they can be, and the outliers are listed with their lines.
Memory stays flat whatever the size of the file.

Read these first, and take the decisions from them:

- `docs/prompts/step-3/README.md`: "Before you start", and the tables "The
  clock and the interval" and "The five questions", there the part on
  `gap_stats`. Those are the choices. This prompt is the procedure.
- `docs/architecture.md`: "The index", from "What the checkpoints are not
  for".
- `docs/project-description.md`: "Decisions made", the line "Answers are
  exact, or they say that they are not".

Then read in `core/src/` what prompts 3 to 5 added: the walk, what the
results share, and the collector of `find_gaps`.

Where this prompt and the README table disagree, stop and report it.

## The histogram

It counts gaps in whole microseconds, in 64-bit numbers. No floating point
and no logarithm touch a record.

- **A gap under 128** has a bucket of its own. These buckets are exact.
- **A gap of 128 or more** is named by two numbers: the place of its
  highest bit, and the six bits after that bit. All gaps with the same two
  numbers share a bucket. A bucket for the place e starts at a multiple of
  2^(e−6) and is 2^(e−6) wide, so it is at most 1/64 as wide as the value
  it starts at.
- **The size is fixed:** 128 buckets, and 64 for each place from 7 to 63.
  That is under 4,000 counters, made once.
- **The middle of a bucket** is its start plus half its width. Every gap
  in the bucket is within 1/128 of the middle, which is under 0.8%.
- **The edge of a bucket** is the first value after it.

Build it as a type of its own, with tests of its own. Step 4 has no use
for it, and the web UI of step 7 may.

## The values

From the collector, exact:

- **`gaps`:** how many.
- **`out_of_order`:** the records of the interval that are earlier than a
  record before them. Their gaps are zero and are counted.
- **The minimum and the maximum,** in microseconds.
- **The sum,** in a number wide enough for twelve million gaps of a
  hundred years. The mean is the sum divided by the count, rounded half up
  to a whole microsecond.

From the histogram:

- **A percentile p** is the gap at place ⌈p × count / 100⌉ of the sorted
  gaps, counted from 1. Calculate the place in whole numbers. Find the
  bucket that holds that place, and take its middle.
- **Round** the middle half up to four significant digits: 1,875,968
  becomes 1,876,000. A value under 10,000 has four digits or fewer and
  stays. Three digits are too few: the rounding can move a value by 0.5%,
  and with the 0.8% of the bucket that is over the 1% that the result
  states. It can also move q3 out of the bucket of the gap at its place.
  Four digits move a value by 0.05% at most, and it stays in its bucket.
- **Then keep it inside** the minimum and the maximum, which are exact.
- **p50, p90, p95 and p99** are reported. p25 and p75 are the q1 and q3 of
  the outliers, made the same way.

The outliers:

- **The fence** is q3 + 1.5 × (q3 − q1), in whole microseconds, from the
  q1 and q3 that are reported. Then it moves up to the edge of the bucket
  it falls in.
- **An outlier** is a gap at or over the fence. Their number is the sum of
  the buckets from that edge on, so it is exact.
- **The list** is the longest outliers, in the form and the order of
  `find_gaps`, with the collector of prompt 5 beside the histogram in one
  walk. It keeps `limit` gaps. Those at or over the fence are the list.
- **When q1 equals q3,** the fence is the edge of the bucket of q3. Every
  gap over that bucket is an outlier. That is Tukey's rule, and it is what
  a log of whole seconds gives.

## The question

The options: `from`, `to`, `limit`, and the two options of the store.

This is the result for `testdata/datetime.log`, and the order of the
fields:

```json
{
  "file": "testdata/datetime.log",
  "time_format": "datetime@start",
  "interval": {
    "first_line": 1,
    "last_line": 50,
    "records": 50
  },
  "gaps": 49,
  "out_of_order": 0,
  "min_seconds": 0.0,
  "max_seconds": 90.0,
  "mean_seconds": 4.172286,
  "percentiles": {
    "p50": 1.876,
    "p90": 6.455,
    "p95": 7.635,
    "p99": 89.65
  },
  "percentile_error": 0.01,
  "outliers": {
    "q1_seconds": 0.1213,
    "q3_seconds": 4.014,
    "fence_seconds": 9.961472,
    "total": 1,
    "returned": 1,
    "truncated": false,
    "gaps": [
      {
        "seconds": 90.0,
        "before": {
          "line": 26,
          "time": "2026-03-14T09:16:09.617",
          "text": "2026-03-14 09:16:09,617 [worker-2] WARN  Lock on table payments still held, next check in 90 s"
        },
        "after": { "line": 27, "time": "2026-03-14T09:17:39.617" }
      }
    ]
  },
  "notes": []
}
```

How these numbers come about, so that you can check the code against them
by hand. The 49 gaps add up to 204,442,000 microseconds. The gap at place
25 is 1,873,000, in a bucket with the middle 1,875,968. q1 is the gap at
place 13, 121,000, with the middle 121,344. q3 is the gap at place 37,
4,012,000, with the middle 4,014,080. The fence is 4,014,000 + 1.5 ×
3,892,700 = 9,853,050, and the edge of its bucket is 9,961,472. If the
code gives other numbers, find out which is right, and report it.

- **`limit`** is 1 to 100, and 10 when not given. It limits the list of
  outliers.
- **`percentile_error`** is always 0.01.
- **With no gap:** `gaps` is 0. The minimum, the maximum, the mean,
  `percentiles` and `outliers` are left out. The note of prompt 5 says
  why.
- **The notes** are those of `find_gaps`.

## Tests

The histogram, alone:

- **Every value from 0 to 100,000,** and powers of two with the values
  one under and one over them up to 2^63: the value is inside its bucket,
  the buckets follow each other with no hole, and the middle is within
  1/128 of the value.
- **Values under 128** are their own middle.
- **The number of buckets** is what the type says, and the largest 64-bit
  number has one.
- **The place:** for a list of values written in the test, the value at
  each place from 1 to the count is in the bucket that the histogram
  names for that place.
- **The count from an edge on** equals a count over the list.

`gap_stats`, against a second calculation that holds every gap of the
interval in memory, sorts them, and works in whole microseconds:

- **The JSON for `datetime.log`** has the values above, and its keys in
  that order.
- **Every file of `testdata/` with a family:** `gaps`, `out_of_order`, the
  minimum, the maximum and the mean are equal. Each percentile is within
  1% of the gap at its place. `outliers.total` equals the number of gaps
  at or over `fence_seconds`, and every gap of the list is one of them.
  Syslog files are asked with the year of their facts.
- **A generated log of 4 MB:** the same comparison. Its five outliers are
  the planted gaps.
- **Intervals:** the same comparison for ten intervals of that log.
- **`syslog.log`:** the gaps are whole seconds, and q1 and q3 fall in few
  buckets. The comparison holds.
- **All gaps equal:** a file made in the test with a record every second.
  The minimum, the maximum, the mean and every percentile are 1, and there
  is no outlier.
- **The rounding:** a file made in the test with one gap of 1 second, ten
  of 1,234,567 microseconds and one of 2 seconds. The median is 1.237: the
  middle of its bucket is 1,236,992. The minimum is 1 and the maximum 2.
- **Inside the minimum and the maximum:** a file whose gaps are all
  1,234,567 microseconds. Every percentile is 1.234567.
- **The mean rounds half up:** two gaps of 1 and 2 microseconds give
  0.000002.
- **`late-burst.log`:** `out_of_order` is 6, the minimum is 0, and the
  maximum is the gap of its facts.
- **Two records:** one gap. Every percentile is that gap.
- **One record, and none:** `gaps` is 0, the other values are not in the
  JSON, and the note is there.
- **`limit`:** 1 on the generated log gives one outlier, a `total` of 5
  and `truncated`. 101 is an error.
- **`no-timestamps.txt`:** the error.

## The speed

One test that is ignored by default. On `target/bench/gen-1gb.log`, with
the index already in the store, it asks for the statistics of the whole
file five times and prints the seconds of each run and the JSON of the
last. It skips with a message when the file is not there.

```powershell
cargo test --release -p liepa-log-core -- --ignored --nocapture
```

Check the answer with what the generator does: every gap that is not
planted is 1 to 40 milliseconds, each as likely as the other. So the
median is near 0.0205 seconds, p99 is near 0.04, and the five outliers are
the planted gaps. Report the numbers beside those of prompt 5. If
`gap_stats` is more than 0.05 seconds slower than `find_gaps`, say where
the time goes before changing anything.

## Rules

- `core` gains no dependency.
- No floating point before a result is written.
- No list of all gaps in memory, outside the tests.
- No timeline. That is prompt 7.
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

1. Name a bucket by the five bits after the highest, and see the test of
   the middle fail.
2. Skip the rounding to four digits, and see the test of the rounding
   fail.
3. Leave the fence where the formula puts it, and count the outliers from
   the start of its bucket. See the count of outliers fail on a file where
   a gap lies in that bucket under the fence. Make that file if no sample
   has one.
4. Round the mean down, and see the test of two gaps fail.

## Report back

- The JSON of `gap_stats` for `syslog.log` with the year 2026, and for
  `late-burst.log`.
- The JSON for the 1 GB file, and the times.
- The size of the histogram in bytes.
- Whether the JSON example of this prompt and the numbers under it were
  right. They were calculated by hand.
- Anything you had to decide that the README table did not settle.
