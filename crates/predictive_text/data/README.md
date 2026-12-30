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
same two original FrequencyWords files under the same licence, with some
memberships confirmed against the VESUM Ukrainian dictionary (GPL-3.0, see
below). The cleaned Ukrainian list above removed most such words (they are
not twice as frequent in Ukrainian as in Russian), so the set is computed
from the originals, before that cleaning:

- Normalize both originals as above (lowercase, `’`/`ʼ` written as `'`,
  counts of equal words added up).
- Keep a word that occurs in both originals, at least 10 times in the
  Ukrainian original, contains no letter found in only one language's
  alphabet (`і`, `ї`, `є`, `ґ` or `э`, `ы`, `ё`, `ъ`), and whose relative
  frequency in the Ukrainian original (its share of that list's total
  count) is at least 0.65 times and less than twice its relative frequency
  in the Russian original. The upper cut is the same one as for the
  cleaned list above.
- Also keep a word from the shipped Russian list that is not in the
  shipped Ukrainian list, occurs at least 1,000,000 times in that shipped
  list (every word in it does; the smallest shipped count is 1,114,866),
  occurs in both originals at a relative-frequency ratio of at least
  0.55, and is a lemma in the hunspell dictionary `uk_UA.dic` from the
  VESUM project (release v6.8.6 of
  [brown-uk/dict_uk](https://github.com/brown-uk/dict_uk), GPL-3.0;
  entries taken before the `/`, a leading `+cs=` dropped, lowercased,
  `’`/`ʼ` written as `'`). The 0.65 cut on its own misses valid Ukrainian
  words that are less frequent in Ukrainian subtitles than in Russian
  ones (for example `агент` at 0.58 and `доктор` at 0.62); the dictionary
  confirms those, while the 0.55 floor keeps out Russian words that occur
  in the Ukrainian source only through mistagged Russian subtitles (at
  roughly 0.4 times, for example `потому` at 0.41).
- Keep only words present in the shipped lists above, sort by bytes and
  compress with `zstd -19`: 4,627 words, 15,002 bytes.

Reproduce it with a short script over the two original files and
`uk_UA.dic`: normalize both originals and the dictionary entries,
intersect the originals, apply the letter, count and ratio conditions
above, add the dictionary-confirmed words, intersect with the shipped
lists, sort, then `zstd -19`.
