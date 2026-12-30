# Word data

## `web-prior.bin.zst`

Taken unchanged from omp (MIT, see `../LICENSE-OMP`). It holds word and word
pair frequencies from Peter Norvig's `count_1w` and `count_2w` lists
(<https://norvig.com/ngrams/>) and the membership of the words in
`/usr/share/dict/words`.

## `words-uk.txt.zst` and `words-ru.txt.zst`

Ukrainian and `ru` word frequencies, one `word count` per line.

- Source: FrequencyWords by Hermit Dave
  (<https://github.com/hermitdave/FrequencyWords>), files
  `content/2018/uk/uk_50k.txt` and `content/2018/ru/ru_50k.txt`, counted from
  the OpenSubtitles 2018 corpus (<https://www.opensubtitles.org>).
- Licence: CC BY-SA 4.0
  (<https://creativecommons.org/licenses/by-sa/4.0/>). The changed lists here
  are under the same licence.

Changes made:

- Words lowercased; `’` and `ʼ` written as `'`; counts of words that become
  equal added up.
- Only words of letters of the language's own alphabet are kept, in Ukrainian
  also with an apostrophe inside the word.
- Vulgar and profane words removed in all their inflections, matched by stems.
- Ukrainian list: much of its source is mistagged `ru` text, so a word without
  `і`, `ї`, `є` or `ґ` that is less than twice as frequent there as in the `ru`
  list is removed. Words with a source count below 10 are removed.
- `ru` list: cut to the 30,000 most frequent words.
- Counts scaled so that each list adds up to the total of the English unigram
  counts.
- Sorted by bytes and compressed with zstd, level 19.

## `words-shared.txt.zst`

Words valid in both Ukrainian and Russian, one per line, derived from the
same two original FrequencyWords files under the same licence. The cleaned
Ukrainian list above removed most such words (they are not twice as frequent
in Ukrainian as in Russian), so the set is computed from the originals,
before that cleaning:

- Normalize both originals as above (lowercase, `’`/`ʼ` written as `'`,
  counts of equal words added up).
- Keep a word that occurs in both originals, at least 10 times in the
  Ukrainian original, contains no letter found in only one language's
  alphabet (`і`, `ї`, `є`, `ґ` or `э`, `ы`, `ё`, `ъ`), and whose relative
  frequency in the Ukrainian original (its share of that list's total
  count) is at least 0.65 times and less than twice its relative frequency
  in the Russian original. The lower cut separates words used in Ukrainian
  text as often as in Russian text from Russian words that occur in the
  Ukrainian source only through mistagged Russian subtitles (at roughly
  0.4 times); the upper cut is the same one as for the cleaned list above.
- Keep only words present in the shipped lists above, sort by bytes and
  compress with `zstd -19`: 4,248 words, 13,912 bytes.

Reproduce it with a short script over the two original files: normalize
both, intersect them, apply the letter, count and ratio conditions above,
intersect with the shipped lists, sort, then `zstd -19`.
