# Daily Mixes that keep to their kind

**Planned 2026-12-24. Steps 1 to 6 were built the same day (§7), with corrections by the listener (§8), and are on the player; step 7 is not built.** The owner, on the Metal mix of that day, which held singers and soft rock: "those are definitely not metal", and "it cant stay like that".

Whose songs they were, and the numbers by artist, come from the owner's own listening. They are kept out of the repository, in `data/mixes-2026-12-24/`.

**In one line:** a song gets into a mix only if it is of the mix's kind and like most of what defines it, a mix is named only for what most of its songs are, and a mix may be shorter but is never filled up with something else.

## 1. What is wrong, measured

Read from the owner's player on 2026-12-24 (498 songs whose sound is known, Adventurousness on Adventurous), and traced through the engine's own code.

**About half of the Metal mix does not sound like metal: 24 of 50 songs** (measured as in §2). The other two mixes have the same fault. It is not the Adventurous setting: with Balanced it is the same.

How they got in, step by step:

| | What happens | What it let in |
|---|---|---|
| 1 | **A broad tag counts as much as an exact one.** A soft and a heavy album are both tagged just "Rock", which makes them 0.65 alike. | Soft rock is in the group that defines the mix |
| 2 | **An album joins a group through one neighbour.** A singer's album is tagged "Rock" too: 0.56 like the soft one, but only 0.17 like the group as a whole. The bar is 0.12. | The singer is in it too |
| 3 | **It is enough to be like one song of the group** (0.2, `min_similarity`). The singer's two songs are 2 of the 17 that define the mix, with 1.5% of its weight. They open the door for all music like them. | Other singers and pop; through the soft album more soft rock |
| 4 | **Two songs by one artist always count as 0.8 alike,** however different they sound. | Four more songs by the singer, 0.23 alike by sound or less |
| 5 | **A mix is filled to 50** as long as anything passes. | The lower half of the list |
| 6 | **The name is the tag that stands out most,** and needs only a quarter of the group's listening. | "Metal" over a mix that is half something else |

The reason shown is misleading as well: it names the strongest song of the mix and not the closest, so a pop song is "like" a metal one, when what let it in was the singer's.

**Raising the bar is not enough.** A soft rock song is 0.29 like the metal group. A jazz singer is only 0.18 like the Jazz group, where she belongs. No single number keeps the one out and the other in. The engine has to know what kind of music a song is.

## 2. What makes it possible now

**The player already has what is needed, for every song it has listened to.** The 128 numbers kept of each song lie along the directions in which the network tells its 400 styles apart (engine doc §2.3). So the styles can be read back from them with one small table, and no song has to be listened to again.

Tried on the Mac with the numbers from the owner's player:

| | |
|---|---|
| Share of metal in a song, against what the whole network says of the whole song (247 songs) | correlation 0.97 |
| Same broad genre as the whole network (247 songs) | 87% |
| A song tagged as metal, jazz or hip-hop has more of it than one tagged otherwise | 96%, 94%, 96% of pairs |
| Songs tagged as metal that come out as metal (share of 0.15 or more) | 57 of 67; the other ten are mostly quiet interludes and ballads |
| Songs by seven artists who are not metal and were in the mix or near it (149 songs) that come out as metal | 2, both live recordings |

One exact style is right much less often (the same first style for 38%), so a mix is to be named for a broad kind, "Metal", and not "Progressive Metal", unless the tags say so.

**Two tests on today's Metal mix:**

| Test | Of today's 50 stay | Left with the limits on artists and albums, from the whole library |
|---|---|---|
| Of the kind, by sound (share of metal 0.15 or more, or tagged so and not contradicted) | 27 | about 37 |
| Like the core: like at least 40% of what defines the mix, by weight, and not like any one song | 26 | about 31 |
| Both | 26 | about 30 |

Two different tests agree on almost every song, and neither leaves one of the songs the owner named. Each also catches mistakes of the other: by sound alone, two live recordings and some loud electronic music would pass.

**Limits of this evidence.** The numbers 0.15 and 40% were chosen on the same songs they were tried on. For the other mixes the second test is too strict as it is (Jazz 17 songs, Hip-Hop 2 with both), because what defines them is itself mixed or only four songs: they need steps 2 and 3 first. And jazz house, jazz to the listener and by tag, sounds like house to the network, so sound must not overrule a clear tag alone.

## 3. The steps

In this order. Steps 1 to 5 belong together: the mixes go on the player when all five are done.

**1. Know the kind of a song.** `os/model/make.py` also writes `styles`, a table of 400 styles by 128 numbers in 8 bits (about 52 KB), beside `model` on the card. It is a file of its own on purpose: another `model` would have another number, and all songs would be listened to again (about 36 minutes). The 400 styles are put together into about 14 kinds that a listener would name: Metal, Rock, Indie, Pop, Electronic, Downtempo, Hip-Hop, Jazz, Brazilian, Soul, Blues, Folk, Classical, World. Each song gets a share of each kind. An exact tag ("Progressive Metal") is a second witness; "Rock", "Pop", "Alternative" and "Unknown" hardly count. A song that was not listened to goes by its tags, and with a broad tag or none it joins only a mix that has its artist's other songs of that kind.

**2. Groups of one kind.** Albums are compared by their kinds in place of the bare tag. A broad tag in common is weak evidence, and an album joins a group by its likeness to the whole group, never through one neighbour. An album that is half one thing and half another counts by its songs. The soft album and the singer's must end outside the metal group; the jazz singer must stay in Jazz.

**3. A song has to fit.** To be in a mix a song is of the mix's kind **and** like the core of it (40% by weight as the first value, less strict for a group of few songs). The same artist is a reason to look at a song and no longer a ticket. This holds for all pools, also for songs often played.

**4. As many songs as fit, up to 50.** Nothing is let in to fill a mix. Adventurousness changes how much is new, never how far from the kind a mix may go.

**5. A name that is true.** A mix is called "Metal" only if at least 80% of the day's songs are metal. Otherwise it gets the broader name that is true ("Rock"), and failing that its artists or "Daily Mix 2". Never "Hip-Hop · Hop". The reason names the song that is really closest.

**6. A place for what is left out.** Today there are three mixes where there could be six, and music that fits none was poured into them. The free places go to kinds of which the library has enough (20 songs that fit, from 4 artists), even if they were hardly played yet. Whether Israeli music gets a mix of its own is the owner's decision (§5).

**7. Checked every time.** `dacos-sync mixes --check` prints for every mix how many songs are of its kind, which are not, and why each was let in. The same count goes into the player's log each day, so that a bad day is seen without asking.

## 4. When it is good

Measured on the owner's library, over 14 days in a row and with all three choices of Adventurousness:

- **No song by the seven artists of §2 in Metal**, on any day.
- At least 90% of the songs of every named mix are of its kind, by the network or by an exact tag.
- At least 3 mixes with 20 songs or more every day.
- **The owner reads the lists of three days and marks what does not belong: at most 1 song in 20.** This is the one that decides, since the first three are measured with the same numbers the engine uses. It is done from a list on the Mac, before anything goes on the player.
- The trial with 24 invented listeners (`data/mix-trial/`) is not worse than now: 74% of picks liked.
- The day's build stays under 1 s on the player (172 ms on 2026-12-24).

Tests that stay in the repository, on an invented library with the same trap: `one_odd_album_does_not_open_the_mix_to_its_neighbours`, `a_broad_tag_does_not_make_two_albums_one_taste`, `a_mix_is_named_for_what_most_of_it_is`, `a_mix_is_shorter_rather_than_filled_with_another_kind`.

## 5. For the owner to decide

**Decided by the owner on 2026-12-24: yes to both.** Israeli music has a mix of its own, and a mix may be shorter than 50. What was asked:

1. **Israeli music: a mix of its own, or spread by how it sounds?** There is enough on the card for a mix of its own. The network hears style and not language, so without a rule for it some would go to Rock or Indie and some to Pop. *Suggested: a mix of its own,* told by the Hebrew in the name of the artist, album or song and by the tag. Hebrew hip-hop could be in either; suggested is Hip-Hop.
2. **Shorter mixes.** Metal would have about 30 songs a day and not 50, and would grow with the library. *Suggested: yes.* The other way is to allow more songs by one artist: now 7 each.

Step 1 needs neither answer.

## 6. What could go wrong

- **The network is wrong about some music,** most likely about jazz house, live recordings and Israeli music, of which it knew little. That is why a clear tag and the likeness to the core count beside it, and why the owner reads the lists.
- **Too strict:** a mix loses songs that belong. `--check` therefore also lists what was just left out.
- **The licence.** The table of styles is made from the network and is under the same terms (CC BY-NC-SA 4.0), so it is not in the repository either. Without the two files the mixes go by tags, and steps 2 to 5 still help.
- **The mixes change once, on the day this comes:** the groups are made anew and the places and names of the mixes with them.

## 7. What was built (2026-12-24)

Steps 1 to 6. The engine doc (§2.4, §4.1, §4.2) describes them as they are.

**Against §4,** on the owner's library with the plays up to 2026-12-24, 14 days in a row with no new plays between them, for each choice of Adventurousness:

| | Result |
|---|---|
| None of the seven named artists in Metal | Met: none on any day |
| 90% of every mix of its kind | Met: 98 to 100%, counted by each song's own sound (first two kinds) or its exact tag alone, without the help of its album and artist that the engine uses. It is still the same network that judges |
| 3 mixes of 20 songs every day | Met with Balanced and Adventurous (5 such mixes). **Not met with Familiar:** 6 mixes of 7 to 18 songs. It was not met before either (3 or 4 mixes of 10 to 24): few songs are known yet, and Familiar limits the new ones |
| The owner reads three days | Shown to the owner, who then had it put on the player. No song was marked, and none was said to be right either |
| The trial with invented listeners | Met: 89% of picks liked where it was 74%, by tags alone; 65% where it was 42%, with sounds. The mixes are shorter and fewer for it (tags: 15 songs a day in place of 25; sounds: 19 in place of 66, 1.9 mixes in place of 2.8). Its library has 199 songs |
| Under 1 s on the player | Met: 0.8 s, with everything grouped anew. 11 ms on the Mac |

The six mixes of the first day have 11 to 50 songs.

**What differs from the plan:**

- **A place is not given to every kind with enough songs.** Built as planned, the trial fell to 49%: the free places went to kinds the listener had tried and skipped, or had owned for months and never chosen. A kind now gets one only if it is not finished clearly less often than the rest, and not left alone over a long time.
- Reggae is a kind too, and Israeli is the sixteenth. Too few Israeli songs for a mix (20, by 4 artists) go by their sound.
- An artist is Israeli if a third of their songs are in Hebrew letters or tagged so, and Hip-Hop if at least half of those are rap.

**Known limits:**

- Israeli music with names in Latin letters and no tag that says so is not recognised until the listener says so, §8.
- Rock is broad: rockabilly and progressive rock can be in one mix. That is true to its name and may still not please.
- A kind of which two artists have nearly everything stays short, since none may have more than a third.
- The numbers were chosen on one library.

**On the player since 2026-12-24**, after the owner was shown the lists: the first mixes there are the Mac's, song by song. **Left:** step 7, and what the owner hears.

## 8. Corrections by the listener (2026-12-24)

The owner, of two ways for the mixes to learn: "start with just the second correction the first one is a wrong assumption". So what a song or an artist is can be said on the player, and nothing is learnt from the sound of skipped songs.

Hold a song or an artist, Kind of Music, the kind, and for a song whether it is said of that song or of all by the artist. It is kept in the listening log, goes before everything DACOS works out, and the day's mixes are made again at once. Automatic takes it back.

Tried on a copy of the owner's data: with an artist with Latin letters said to be Israeli, their 4 songs in two other mixes left, 4 came up in Israeli, and all else stayed. In the build on the player since 2026-12-24; not used there yet.
