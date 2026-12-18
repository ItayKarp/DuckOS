# DACOS recommendation algorithm for the TempoTec V1 / V1-A (Daily Mixes + weekly Discover)

Notes written 2026-12-18. Reviewed design: `docs/recommendation-engine.md` (draft v0.1, 2026-11-10), which assumed a larger ARM device with Wi-Fi.

How to read these notes:

- **Cited Findings** are facts checked against a source during this research session. Where only a secondary source or an old source was found, the bullet says so.
- **Inferences** hold the design recommendations, formulas, pseudocode and all runtime/memory estimates. The estimates are arithmetic from the stated hardware limits; nothing was measured on the device.
- **Gaps** list what could not be verified, including facts I believe to be true from background knowledge but did not re-check.

Three findings change the existing design the most:

1. **Neural audio embeddings cannot be computed on the player**, so a Mac "companion analyzer" that writes compact sidecar files to the SD card is the centre of the design.
2. **ListenBrainz LB Radio has required a login token since 11 Dec 2025**, so the "anonymous Option A" discovery mode in the existing doc no longer works as written.
3. **The single 21-day exponential affinity score should be split in two**: an ACT-R power-law "activation" (what you want to hear now) and a Beta-smoothed "valuation" (whether you finish it when it plays).

---

## 1. What is publicly known about Spotify, Apple Music, YouTube Music and Deezer mixes, and what transfers to a single-user local library?

### Takeaway
Public detail is thin and mostly high-level. The ideas that transfer are: cluster at the **artist** level, order mixes by share of listening, blend known favourites with new material, weight skips by context, use time of day, and use small bandits for shelf order and explanations. Collaborative filtering itself does not transfer, but it can be borrowed through ListenBrainz at sync time.

### Cited Findings
- Spotify says Daily Mix uses "clustering technology" to find distinct subgroupings in a user's listening, looking for groupings of the user's **most commonly listened-to artists**. There are up to six mixes, ordered by how much of the user's listening inspired each, and each blends new suggestions with known favourites. This is a 2018 source; no newer primary description was found. — [Spotify Newsroom, 2018](https://newsroom.spotify.com/2018-05-18/how-your-daily-mix-just-gets-you/)
- Spotify daylist updates several times a day from what the user typically streams at that time of day and week. Its titles come from an ML system over thousands of descriptors, and tracks are chosen to match both the descriptor and the time of day. Sources disagree on update frequency (three times, six times, "every few hours"). — [Spotify Newsroom daylist tag](https://newsroom.spotify.com/tag/daylist); [Trusted Reviews explainer](https://www.trustedreviews.com/explainer/what-is-spotify-daylist-4417204)
- Spotify's home page uses a contextual bandit ("BaRT", McInerney et al., RecSys 2018) that jointly learns which content and which *explanation* each user responds to, while balancing exploration and exploitation. It reported a significant stream-rate improvement over non-bandit methods. — [James McInerney's summary of the paper](https://jamesmc.com/blog/2018/10/1/explore-exploit-explain)
- YouTube Music's ranking uses Transformers over the sequence of user actions so that the meaning of a skip depends on context. Google's example: at the gym a user may play upbeat music they would normally skip, so those skips should get a lower attention weight. The pipeline is retrieval, ranking, filtering; Google reports fewer skips and more listening time. — [Google Research blog, Aug 2024](https://research.google/blog/transformers-in-music-recommendation/)
- Deezer "Flow Moods" lets the user pick one of six moods (Chill, Focus, Melancholy, Motivation, Party, You & Me) and builds the playlist from collaborative filtering, **audio content analysis** and mood annotations from curators. — [Bontempelli et al., RecSys 2022](https://arxiv.org/abs/2207.11229)
- Deezer's cold-start system for new users clusters users from heterogeneous signals and serves semi-personalized recommendations per cluster. — [Briand et al., 2021](https://arxiv.org/abs/2106.03819)
- Deezer "Track Mix" (seed-track playlists, released 2022) compared a Transformer trained on millions of user-playlist sequences against collaborative filtering. — [Bendada et al., RecSys 2023](https://arxiv.org/abs/2307.03045)
- On Deezer, about **84% of tracks in listening sessions are repeats** (ground-truth repeat ratio 83.79% in a dataset of ~900 M events from 4 M users). — [Tran et al., RecSys 2025](https://arxiv.org/abs/2507.17356)
- Discover Weekly is described by secondary explainers as a blend of collaborative filtering (implicit feedback such as stream counts and saves), content-based filtering and audio analysis. No primary Spotify engineering source was retrieved. — [HackerNoon explainer](https://hackernoon.com/spotifys-discover-weekly-how-machine-learning-finds-your-new-music-19a41ab76efe)

### Inferences
- **Transfers directly**
  - *Cluster artists (or albums), not tracks.* Spotify's own description is artist-level. This also gives fewer points, more stability and names people recognise.
  - *Order mixes by listening share.* "Daily Mix 1" should be the largest taste.
  - *Mostly familiar music.* With ~84% repeats in real sessions, a default of roughly 70–75% already-heard tracks per mix is supported by data, not just taste.
  - *Context-weighted skips.* A skip is evidence about the moment as well as the track (see §3).
  - *Time-of-day ordering.* A daylist-style "right now" ordering of the home shelf needs only a small per-cluster histogram.
  - *Mood shelves from audio classifiers.* Flow Moods uses audio content analysis; the companion can produce mood/energy scores per track (see §5).
  - *Tiny bandits.* BaRT's idea works with one user if the arms are coarse (pool quotas, shelf order, explanation style), not individual tracks.
- **Does not transfer**
  - Playlist-continuation Transformers and matrix factorisation need millions of users or playlists.
  - Any on-device collaborative filtering. The substitute is ListenBrainz's server-side similarity and CF, fetched by the Mac companion (§8).
- **A local-library advantage the services lack:** "discovery inside what you already own". A 50k-track library is mostly unheard by its owner. The existing design lumps unheard and forgotten tracks into one "rediscovery" pool; they should be separate pools with separate quotas.

### Gaps
- **Apple Music** (personal mixes, Autoplay): no reliable engineering source was found. A page quoting an Apple "2023 recommendation white paper" could not be verified and is not used.
- **YouTube Music My Mix / Supermix**: nothing specific beyond the general Google Research post.
- **Discover Weekly**: the original Spotify engineering talk (Newett / Johnson) was not retrieved; only secondary explainers.
- Spotify's diversity research ("Algorithmic effects on the diversity of consumption on Spotify", Anderson et al., WWW 2020) is relevant to filter bubbles but was not re-read this session.

---

## 2. Which research results (playlist continuation, session-based recommendation, skip prediction, bandits, repeat consumption, calibration, flow) are worth implementing here?

### Takeaway
Implement four things: ACT-R base-level activation for relistening, Beta-Bernoulli smoothing with Thompson sampling for skips and exploration, Steck-style calibration for proportions, and session co-play as graph edges. Skip everything that needs many users.

### Cited Findings
- **ACT-R for relistening** (Reiter-Haas et al., RecSys 2021; 150 Last.fm users, 1.69 M events, sessions split at 30-minute gaps):
  - Base-level activation is `B_i = Σ_j (t_ref − t_ij)^(−d)`. Setting d = 0 approximates most-popular; very large d approximates most-recent.
  - R-precision: base-level with default d = 0.5 scored 0.1038; with d = 0.86 fitted to the one-week horizon, 0.1049; with d = 1.737 fitted to all of 2019, 0.0990.
  - Adding session co-occurrence ("spreading", `P(i ∈ C_j) / P(i)`) raised it to 0.1104; the best combination (base + spreading + valuation) reached 0.1112.
  - "Valuation" alone, built from listen-duration ratio, was weak (0.0599 ratio, 0.0475 discrete).
  - Embedding-similarity "partial matching" alone (0.0390) was no better than noise (0.0400).
  - MostRecent is a strong baseline (0.1017). A transition-probability model was best at predicting the single next track (hit rate 0.159) but poor on the rest of the session.
  - Learned component weights gave no gain over an unweighted sum.
  - — [Reiter-Haas et al.](https://arxiv.org/abs/2108.02138)
- **Deezer follow-ups:** PISA (RecSys 2024) builds ACT-R-inspired attention into a Transformer. REACTA (RecSys 2025) predicts ACT-R-like activation for *unheard* tracks from audio embeddings, using decay α = 0.5, and raised exploration NDCG from 2.36% to 3.30% over PISA. A pure ACT-R repeat model still had the highest overall NDCG (10.74%) but recommends nothing new. — [PISA](https://arxiv.org/abs/2408.16578); [REACTA](https://arxiv.org/abs/2507.17356)
- **Ex2Vec** (Deezer, RecSys 2023) models repeat listening through the mere-exposure effect and is evaluated on predicting future repeats. — [Sguerra et al.](https://arxiv.org/abs/2311.10635)
- **Skip prediction:** the Spotify Sequential Skip Prediction Challenge released ~130 M sessions (160 M in the full dataset, ~3.7 M tracks). The task predicts skips from the immediately preceding interactions in the session, with the `skip_2` field as ground truth. — [Brost et al.](https://arxiv.org/abs/1901.09851)
- **Skip types:** Meggetto et al. (CIKM 2021) found four session-level skipping types on Spotify data, stable across session lengths, whose distribution varies with time of day, weekday/weekend and playlist type. — [Strathclyde record](https://strathprints.strath.ac.uk/78436/)
- **Playlist continuation:** in the RecSys Challenge 2018, 113 teams submitted to the main track; the best R-precision was 0.2241 and NDCG 0.3946. The creative track, which allowed external data, did no better (0.2233). — [Zamani et al.](https://arxiv.org/abs/1810.01520)
- **Calibration:** Steck's method is a post-processing re-ranker that trades relevance against the KL divergence between the user's category distribution `p(c|u)` and the list's distribution `q(c|I)` with a weight λ. The greedy procedure has a (1 − 1/e) guarantee because the objective is submodular. — [Steck, RecSys 2018 (DOI)](https://dl.acm.org/doi/10.1145/3240323.3240372); [slides](https://www.slideshare.net/slideshow/calibrated-recommendations/118205343); [2025 survey](https://arxiv.org/html/2507.02643v1)
- **Thompson sampling:** for a Bernoulli reward, model each arm with a Beta posterior starting at Beta(1,1), sample from it and play the best sample. Chapelle & Li found it highly competitive with UCB and argued it should be a standard baseline. — [Chapelle & Li, NIPS 2011](https://papers.nips.cc/paper/2011/hash/e53a0a2978c28872a4505bdb51db06dc-Abstract.html)

### Inferences
| Research idea | Verdict for DACOS | Why |
|---|---|---|
| ACT-R base-level activation | **Implement (v0)** | Best single predictor of relistening; O(events) to compute; d = 0.5 works without fitting |
| Session co-play ("spreading") | **Implement (v2)** as sparse edges | Gave ~5% relative gain on top of base-level; cheap |
| Beta-smoothed completion rate | **Implement (v0)** | Fixes unstable skip rates on tracks with 1–3 plays |
| Thompson sampling | **Implement (v2)** at coarse levels | Principled exploration with tiny data; needs only a seeded RNG |
| Calibration (Steck) | **Implement (v1)** | Keeps sub-styles of a mix, and the set of mixes, in proportion to listening |
| Audio-predicted activation for unheard tracks (REACTA idea) | **Implement in simple form (v1)** | Neighbour-averaged priors approximate it without training a network |
| Context-dependent skip weighting | **Implement (v0)** as rules | Supported by Google and Meggetto; no model needed |
| Playlist-continuation models, item2vec on tracks, RNN/Transformer session models | **Do not implement** | Need orders of magnitude more data than one user has |
| Next-track transition models | **Do not implement** | Good only for the single next track, and the user's own transitions are mostly album order |

- The Reiter-Haas result that embedding similarity alone is no better than noise at predicting relistening is a warning for the existing design, where `0.45·sim` is the largest scoring term. Similarity should define *which taste a track belongs to*; activation and valuation should decide *which tracks get picked*.
- The weak "valuation" result does not mean skips are useless. It means completion ratio is a poor predictor of *what you will choose to replay*. It is still the right signal for *what not to put in a mix*.

### Gaps
- Results above come from multi-user datasets. There is no published evaluation of these methods on one person's local library; the offline replay in §10 is how to find out.
- The exact Steck KL formula and greedy rule were taken from summaries and slides, not from the paper text.
- Flow and transition literature (e.g. Bittner et al. on playlist sequencing, DJ harmonic-mixing studies) was not searched this session. Sequencing recommendations in §4 are engineering judgment.

---

## 3. Is the affinity formula sound? What should replace it?

### Takeaway
No. One exponentially decayed sum mixes two different questions and forgets too fast. Replace it with (a) ACT-R power-law **activation** from positive listens and (b) a hierarchical Beta **valuation** from completions versus context-weighted skips. Add per-cluster time-of-day context. Do not train track-level item2vec on one user's sessions.

### Cited Findings
- ACT-R base-level activation with d = 0.5 performed almost as well as a fitted decay; a decay fitted on a long window (1.737) performed worse than the default. — [Reiter-Haas et al.](https://arxiv.org/abs/2108.02138)
- A valuation built only from listen-duration ratio predicted relistening poorly, whereas frequency and recency predicted it well. — [Reiter-Haas et al.](https://arxiv.org/abs/2108.02138)
- Skip meaning depends on context (Google's gym example), and skipping behaviour clusters into session-level types that vary with time of day and playlist type. — [Google Research](https://research.google/blog/transformers-in-music-recommendation/); [Meggetto et al.](https://strathprints.strath.ac.uk/78436/)
- Spotify's public dataset defines several skip thresholds and uses `skip_2` as ground truth, i.e. even Spotify does not treat "skip" as one thing. — [Brost et al.](https://arxiv.org/abs/1901.09851)
- AudioMuse-AI's "sonic fingerprint" also uses exponential decay (30-day half-life) over top-played songs, so the existing formula matches common hobby practice. — [AudioMuse-AI algorithm page](https://neptunehub.github.io/AudioMuse-AI/ALGORITHM)

### Inferences

**Problems with the existing formula**

1. *It forgets too fast for an owned library.* With a 21-day half-life, a play from 90 days ago keeps 0.5^(90/21) ≈ 5% of its weight, and one from 180 days ago 0.26%. Under a power law with d = 0.5 (weight 1 at one day), the same plays keep 10.5% and 7.5%. Combined with the "last 90 days, top 500" seed rule, an album loved last spring vanishes from the taste model.
2. *It mixes "how much" with "how well".* Plays add and skips subtract in the same sum, with no normalisation by exposure. A track played 100 times and skipped 30 times looks the same as one played 70 times and never skipped.
3. *The logistic squash saturates.* Heavily played tracks all map to ≈1.0, so ordering among favourites is lost.
4. *Skips are nearly context-free.* Only whole-library shuffle is discounted.
5. *The like bonus (+3.0, no decay) is arbitrary* and cannot be compared with decayed play weights.

**Replacement: two quantities per track**

*Event reward.* For an event on a track of duration `D` with `L` listened:

```
r = L / D
completed      : r ≥ 0.8 or L ≥ 240 s             → positive, weight 1.0
partial        : 0.3 ≤ r < 0.8                     → positive, weight 0.3
early skip     : r < 0.3 and L < 30 s              → negative, weight c(e)
session end    : stop/pause with nothing after it  → ignored (censored, not a skip)

intent multiplier on positives:  manual pick / album / search = 1.0
                                 auto-advance inside a mix     = 0.5
skip context weight c(e):  L < 2 s (flicking through)          = 0.1
                           3+ consecutive skips within 60 s    = 0.3 each
                           next action is a manual pick        = 0.3
                           whole-library shuffle               = 0.5
                           otherwise                           = 1.0
```

*Activation (what you want now), ACT-R base-level:*

```
B(t) = ln( Σ_{positive events j on t}  w_j · max(Δt_j, 0.25 day)^(−d) ),   d = 0.5
```

`w_j` is the positive weight times the intent multiplier. Fit `d` once on imported history by grid search over {0.3, 0.5, 0.7, 0.9}; expect 0.5–0.9.

*Valuation (do you finish it when it plays), hierarchical Beta:*

```
global   p_g = overall completion rate, from all events
artist   p_a = (C_a + 5·p_g) / (N_a + 5)
album    p_b = (C_b + 4·p_a) / (N_b + 4)
track    α_t = 3·p_b + Σ decayed positives      β_t = 3·(1 − p_b) + Σ decayed c(e)
         q(t) = α_t / (α_t + β_t)               decay half-life 180 days
like     α_t += 6, never decayed
hide     excluded everywhere
```

For a never-played track with no artist or album history, replace `p_b` by the similarity-weighted mean of `q` over its audio neighbours that have at least 3 exposures. This is the cheap version of REACTA's audio-predicted activation.

*How they are used*

| Quantity | Use |
|---|---|
| `exp(B)` | Weight of a track as a taste seed; sampling weight in the Familiar pool |
| `q` (posterior mean) | Gate and penalty: drop candidates with `q < 0.35` and ≥ 4 exposures |
| `q̃ ~ Beta(α, β)` (Thompson sample, date-seeded) | Ranking in the Rediscover and Unheard pools, so uncertain tracks get tried |
| last-play time | Satiation: exclude if played < 24 h ago; halve the score if < 72 h |

Satiation must stay separate, because ACT-R recency would otherwise boost the track you played five times yesterday.

**Time-of-day and day-of-week context.** Per-track context is too sparse. Keep one small table per cluster: 4 dayparts × weekday/weekend = 8 bins, with Dirichlet smoothing (add 1 per bin). Use it only to order the mixes on the home screen and to pick the "right now" mix. A music player has one extra free context signal: the **output route** (Bluetooth versus wired). Log it in every event from day one, even if v0 ignores it.

**Session co-occurrence embeddings: not feasible at track level.** A user with 50k plays over a 20k-track library averages 2.5 plays per track; skip-gram embeddings need far more. Use co-play in two cheaper ways instead:
- *Sparse track edges:* for the few hundred most-played tracks, keep the top 8 co-played tracks by positive PMI with a minimum count of 2.
- *Album/artist-level PMI:* dense enough to use as a clustering signal (§4).

In both cases ignore adjacent tracks of the same album played in album order; that reflects track order, not taste.

**Clock caveat.** Decay needs a trustworthy clock, and the player probably has no network time. Have the companion set the clock at every sync. If the clock is ever untrusted, fall back to "listening days" (a counter that increments on each calendar-day change observed while playing) so decay degrades gracefully instead of corrupting.

### Gaps
- No study was found that compares power-law and exponential decay for a single user's *owned* library; the argument above is arithmetic plus the Last.fm result.
- The skip-context weights are proposed starting values, not fitted. They should be tuned in replay (§10).
- Whether the V1 has a battery-backed RTC was not checked in this research strand.
- A constant-memory approximation of the ACT-R sum (e.g. Petrov's 2006 hybrid approximation) exists in the literature but was not verified here. It is not needed: one user's whole event log is a few megabytes and can be re-scanned daily.

---

## 4. Clustering: is weighted spherical k-means with k = 3..6 plus Hungarian matching a good choice? How to keep mixes stable and well named?

### Takeaway
It works but is not the best fit. Cluster **albums** (or artists) with deterministic agglomerative clustering on a blended audio + style-tag + co-play similarity, re-cluster weekly, and assign daily with hysteresis. Name mixes from Discogs style labels predicted by the same audio model. With k ≤ 6, identity matching needs only a brute-force search over 720 permutations, not the Hungarian algorithm.

### Cited Findings
- Spotify groups the user's most-listened **artists** into up to six mixes. — [Spotify Newsroom](https://newsroom.spotify.com/2018-05-18/how-your-daily-mix-just-gets-you/)
- AudioMuse-AI supports K-Means, DBSCAN, GMM and Spectral clustering and picks among parameter sets with an evolutionary search. Its fitness is a weighted sum of silhouette, inverted Davies-Bouldin, Calinski-Harabasz, and mood/feature diversity and purity. It names playlists from tempo band plus top moods (e.g. `Happy_Party_Fast`), optionally rewritten by an LLM. — [AudioMuse-AI algorithm page](https://neptunehub.github.io/AudioMuse-AI/ALGORITHM)
- Essentia's Discogs-EffNet models are trained on Discogs metadata. One variant classifies **400 Discogs styles**; others are contrastive models targeting artist, label, release, track or "multi" similarity. A newer MAEST model covers 519 styles. — [Essentia models](https://essentia.upf.edu/models.html)
- Plex's sonic analysis places every track, album **and artist** as points in one N-dimensional space and defines "sonically similar" as closeness in that space. It was introduced partly because metadata is missing for obscure music. This is a 2021 source. — [Plex blog](https://www.plex.tv/en-au/blog/super-sonic-get-closer-to-your-music-in-plexamp/); [TechCrunch 2021](https://techcrunch.com/2021/08/12/plexs-new-feature-matches-your-sonically-similar-music-to-make-playlists)
- In the ACT-R study, embedding similarity built from user tags was a poor predictor on its own, while co-occurrence in sessions helped. — [Reiter-Haas et al.](https://arxiv.org/abs/2108.02138)

### Inferences

**Weaknesses of the current choice**
- k-means++ starts from random seeds, so results move from day to day; Hungarian matching fixes the labels but not the membership churn.
- Silhouette on high-dimensional cosine data tends to favour very small k and changes its mind easily.
- Clustering 500 individual tracks lets one obsessively replayed album form its own cluster.
- A centroid of a non-round cluster can sit where no liked track is; "the 400 tracks nearest the centroid" are then the most average tracks, and the same ones every day.

**Recommended method**

1. *Units:* albums with positive activation (sum of `exp(B)` over their tracks), top 600 by activation. Albums are stylistically more uniform than artists and are the natural unit in a FLAC collection. Fall back to artists if album tags are poor.
2. *Similarity between albums a and b:*
   ```
   W(a,b) = 0.5·cos(audio_a, audio_b) + 0.3·cos(style_a, style_b) + 0.2·coplay_pmi(a,b)
   ```
   `audio` is the mean track embedding; `style` is the mean predicted-style vector (or tag vector from MusicBrainz genres in v0). Missing components drop out and the rest are renormalised.
3. *Algorithm:* average-linkage agglomerative clustering, activation-weighted. It is deterministic, needs no initialisation, and produces a dendrogram.
4. *Choosing K:* cut the tree at the K in 3..6 that maximises weighted within-cluster similarity, subject to each cluster holding ≥ 8% of activation mass. Albums in clusters that fail the mass rule go to their nearest surviving cluster.
5. *Stability:*
   - Re-cluster weekly, or when more than 25% of activation mass sits in albums not seen at the last clustering.
   - Daily, only re-assign: an album keeps yesterday's cluster unless another cluster is better by a margin (hysteresis, e.g. 0.05 in similarity).
   - Match new clusters to old slots by maximising summed overlap of activation mass; with K ≤ 6 try all permutations.
   - A slot keeps its number and colour until its cluster dies; a new cluster takes the lowest free slot.
6. *Naming:* title = the one or two Discogs styles with the highest lift (share in cluster ÷ share in library), e.g. "Hard Bop · Modal". Subtitle = top three artists by activation. Keep "Daily Mix N" as a fallback when no style has lift above 2.
7. *The dendrogram is reusable:* cutting one level deeper inside a big cluster gives sub-styles for calibration (§7) and for "more like this half of the mix".

**Why not the alternatives**

| Alternative | Verdict |
|---|---|
| HDBSCAN | Number of clusters is uncontrollable and density estimates are poor in 64 dimensions without a UMAP step. More code for no clear gain at ≤ 600 points. |
| Gaussian or von Mises-Fisher mixtures | Soft membership is attractive, but EM also needs random starts and only diagonal covariance is estimable from a few hundred points. |
| Leiden on kNN + co-play graph | Good at "things I play together", but randomised, has a resolution parameter, and no Rust implementation was verified. Agglomerative clustering on the same blended similarity gets most of the benefit deterministically. Revisit only if clusters look wrong in practice. |
| Hierarchical with genre priors | This is the recommendation: the style term in `W` is the genre prior. |

**Genre/tag priors versus audio embeddings.** They are less different than they look: Discogs-EffNet was trained to predict Discogs styles, so its embedding space is already organised by human genre labels. Use audio for similarity (it covers every file, including untagged and obscure ones) and the predicted style labels for names and calibration. File genre tags and MusicBrainz genres are the v0 substitute when no audio analysis exists.

### Gaps
- No evidence was found comparing clustering algorithms on personal-library taste data; AudioMuse-AI's approach of trying several and scoring them is the closest public practice.
- Day-to-day stability numbers (Jaccard overlap of artist sets per slot) must be measured in replay; the hysteresis margin is a starting value.

---

## 5. Audio embeddings in 2026 and the companion analyzer: which model, which licence, what quantization, and what can still run on the player?

### Takeaway
No current music embedding model fits a 1 GHz MIPS with 32–64 MB RAM. Compute embeddings on the Mac with **Essentia Discogs-EffNet** (ONNX, CC BY-NC-SA 4.0), reduce 1280-d to **64-d with PCA and store as int8 with one global scale**, and ship them to the SD card with DSP features, style labels and IDs. On the player, only bliss-style DSP features are realistic as a fallback.

### Cited Findings

**Models and licences**

| Model | Output | Size | Licence | Source |
|---|---|---|---|---|
| Essentia Discogs-EffNet (style classifier + contrastive artist/label/release/track/multi variants) | 1280-d embedding (multi variant); 400 styles | Not stated on page | CC BY-NC-SA 4.0 for all MTG models; proprietary licence on request | [Essentia models](https://essentia.upf.edu/models.html); [model JSON](https://essentia.upf.edu/models/feature-extractors/discogs-effnet/discogs_multi_embeddings-effnet-bs64-1.json) |
| Essentia MAEST (5/10/20/30 s inputs; `discogs-maest-30s-pw-519l` newest, ~4 M tracks, 519 styles) | Token embeddings; CLS token recommended | Not stated | CC BY-NC-SA 4.0 | [Essentia models](https://essentia.upf.edu/models.html) |
| MusiCNN (MSD tagger) | 200-d | ~787 K parameters | ISC in the original repo; Essentia's copy is CC BY-NC-SA 4.0 | [musicnn repo](https://github.com/jordipons/musicnn); [Essentia ISMIR 2020 abstract](https://program.ismir2020.net/static/lbd/ISMIR2020-LBD-439-abstract.pdf) |
| OpenL3 | 512-d or 6144-d | Not stated | Not checked | [Essentia models](https://essentia.upf.edu/models.html) |
| MERT-v1-95M | 768-d | 95 M parameters, 12 layers | CC BY-NC 4.0 | [Hugging Face model card](https://huggingface.co/m-a-p/MERT-v1-95M) |
| MuQ / MuQ-MuLan (Jan 2025) | Not stated | ~310 M / ~700 M parameters | Code MIT; weights CC BY-NC 4.0 | [MuQ repo](https://github.com/tencent-ailab/MuQ); [model card](https://huggingface.co/openmuq/muq-large-msd-iter); [paper](https://arxiv.org/abs/2501.01108) |
| MusicFM | 1024-d | 330 M parameters | Not found | [comparison paper](https://arxiv.org/html/2505.16306v1) |
| LAION-CLAP music checkpoint (`music_audioset_epoch_15_esc_90.14.pt`) | 512-d projection by default | 2.35 GB checkpoint file | CC0-1.0 on the Hugging Face repo | [LAION-CLAP repo](https://github.com/LAION-AI/CLAP); [checkpoint host](https://huggingface.co/lukewys/laion_clap) |

- Essentia provides ONNX versions of Discogs-EffNet and MAEST with dynamic batch size, alongside TensorFlow `.pb` files. — [Essentia models](https://essentia.upf.edu/models.html)
- Essentia's page says `discogs-maest-30s-pw` performed most competitively in most downstream tasks. — [Essentia models](https://essentia.upf.edu/models.html)
- The existing DACOS doc states the Essentia licence as CC BY-NC-**ND**; the models page now says CC BY-NC-**SA** 4.0. — [Essentia models](https://essentia.upf.edu/models.html)
- AudioMuse-AI runs MusiCNN (200-d, ONNX) and CLAP (512-d) and lists a minimum of a 4-core AVX2 CPU with 8 GB RAM; a Raspberry Pi 5 with 8 GB is a tested setup. — [AudioMuse-AI repo](https://github.com/NeptuneHub/AudioMuse-AI); [algorithm page](https://neptunehub.github.io/AudioMuse-AI/ALGORITHM)
- The Ingenic X1000 is a single MIPS XBurst core up to 1.0 GHz with a double-precision FPU, 16 KB + 16 KB L1 cache, 128 KB L2 cache and 32 or 64 MB of in-package LPDDR. — [CNX Software](https://www.cnx-software.com/2015/09/22/ingenic-x1000-mips-processor-and-x1000-phoenix-board-target-iot-and-embedded-applications/); [Wikipedia: Ingenic](https://en.wikipedia.org/wiki/Ingenic_Semiconductor)

**Quantization**

- Int8 scalar quantization keeps about 97% of retrieval NDCG@10 without rescoring and about 99% with rescoring, at 4× smaller than float32 (text-embedding benchmark). Binary keeps ~92.5% / ~96%. Calibration ranges come from per-dimension min/max over a calibration set, and the choice of calibration data matters. — [Hugging Face blog](https://huggingface.co/blog/embedding-quantization)
- Elastic measured an average 1.05% relative drop in nDCG@10 for an int8 index. — [Elastic Search Labs](https://www.elastic.co/es/search-labs/blog/evaluating-scalar-quantization)
- Product quantization gives 4× to 64× compression but computes distances through lookup tables and needs codebook training. — [Qdrant guide](https://qdrant.tech/articles/vector-quantization-guide/)
- AudioMuse-AI stores vectors as int8 by default and re-ranks the over-fetched shortlist with exact float32 vectors. — [AudioMuse-AI algorithm page](https://neptunehub.github.io/AudioMuse-AI/ALGORITHM)

**Rust inference on the Mac**

- The `ort` crate wraps ONNX Runtime and has a Core ML execution provider that can be limited to CPU, CPU+GPU or CPU+Neural Engine. — [ort source](https://docs.rs/crate/ort/latest/source/src/ep/coreml.rs); [ONNX Runtime Core ML docs](https://onnxruntime.ai/docs/execution-providers/CoreML-ExecutionProvider.html)

**DSP-only analysis (bliss-rs)**

- bliss-rs (crate `bliss-audio`, version 0.14.0) is GPL-3.0. Its analysis vector has 23 features: tempo, zero-crossing rate, mean and standard deviation of spectral centroid, rolloff, flatness and loudness, and 13 chroma-derived features (interval classes, triad types and their norms). — [bliss-rs repo](https://github.com/Polochon-street/bliss-rs); [AnalysisIndex docs](https://docs.rs/bliss-audio/latest/bliss_audio/enum.AnalysisIndex.html)
- bliss-rs analysed 10,000 files in about 56 minutes with FFmpeg decoding and about 65 minutes with pure-Rust Symphonia (≈ 0.34–0.39 s per song; the README does not name the hardware). — [bliss-rs repo](https://github.com/Polochon-street/bliss-rs)

### Inferences

**Why not on the player (rough numbers, not measured)**
- *Memory:* MERT-95M is ~380 MB of float weights, MuQ ~1.2 GB, the CLAP checkpoint is 2.35 GB. None fits in 32–64 MB. Only MusiCNN (~3 MB) and an int8-quantized EfficientNet-B0-class model (~5 MB) fit at all.
- *Speed:* an EfficientNet-B0-class network costs on the order of 0.1 G multiply-adds per ~2 s mel patch. Thirty seconds of audio is ~15 patches, so ~1.5 G multiply-adds. A scalar MIPS FPU might manage 50–100 M per second, giving 15–30 s per track; 50k tracks would be 9–17 days of continuous CPU. The existing doc's "≈ 2 s per track" is not achievable with a neural model on this chip.
- *Cache:* 128 KB of L2 means every layer's weights and activations miss cache.

**Model choice:** Discogs-EffNet, `discogs_multi` or `discogs_track` contrastive variant for similarity, plus the 400-style classifier head for names. Reasons: built for similarity; small CNN; official ONNX; style labels for free; non-commercial licence is acceptable here. MAEST is the upgrade if style accuracy disappoints (heavier, 30 s input). CLAP is only worth adding later for text search ("play something rainy").

**Companion analyzer (`dacos-sync analyze`, Rust, runs when music is copied)**

```
for each new or changed audio file:
  decode with Symphonia → mono
  A. 16 kHz → mel front end matching Essentia's → Discogs-EffNet (ort, Core ML)
       mean-pool patch embeddings over the whole track   → 1280-d float (cached on the Mac)
       style head                                        → top-3 of 400 styles with weights
       optional classifier heads                         → mood / danceability / voice-instrumental
  B. DSP at native rate
       EBU R128 loudness + loudness range, tempo + confidence, key → Camelot + confidence,
       spectral centroid / flatness, onset density, energy;
       separate tempo and energy for the first and last 20 s (for transitions)
  C. identity
       MusicBrainz recording / artist / release-group IDs and ISRC from tags;
       content hash of the audio stream
after all files:
  project with a frozen PCA basis to 64-d, L2-normalise, scale by one global factor, round to i8
  build the 24-nearest-neighbour graph over the library
  write the sidecar files
```

- Keep the 1280-d float embeddings on the Mac (50k × 1280 × 4 B ≈ 256 MB). Then the PCA basis, dimension or quantization can change later without re-analysing audio.
- Expected Mac cost: decoding dominates; a few tenths of a second per track, so a few hours once for 50k tracks and seconds for each new album. This is an estimate.
- **Golden test:** reproduce Essentia's mel front end exactly and check the Rust output against Essentia's Python output on ~10 tracks (cosine > 0.99) before trusting any embedding.

**Dimensionality reduction and quantization**
- *PCA to 64-d, no whitening.* Whitening amplifies the noisy low-variance directions.
- *Freeze and version the basis.* Fit it once (on the user's library or a public set) and store a `pca_version`; discovery candidates and future tracks must use the same basis.
- *One global int8 scale, not per-dimension min/max.* After L2 normalisation, clip at the 99.9th percentile of absolute component values and scale to ±127. A single scale keeps integer dot products proportional to cosine. With components around 0.125 RMS and a step of ~0.004, the cosine error is on the order of 0.001.
- *Acceptance test:* recall@20 of int8-64 neighbours against float-1280 neighbours ≥ 0.85 on the user's own library; otherwise go to 96-d.
- *Product quantization is not needed.* 50k × 64 B = 3.2 MB. Consider it only above ~200k tracks; on a CPU without SIMD, 16 table lookups per vector would actually be faster than 64 multiply-adds.

**Sidecar layout on the SD card (`/.dacos/rec/`, little-endian, fixed-width rows indexed by dense track index)**

| File | Row | 50k tracks | Content |
|---|---|---|---|
| `manifest.json` | — | < 1 KB | model id, `pca_version`, feature schema version, track count, build time |
| `tracks.idx` | 16 B | 0.8 MB | content hash (u64), path offset (u32), flags (u32) |
| `vec64.i8` | 64 B | 3.2 MB | quantized embedding |
| `feat.bin` | 48 B | 2.4 MB | tempo, key, loudness, range, energy, intro/outro tempo and energy, mood scores, year, duration, top-3 style ids + weights, artist index, album index |
| `knn.bin` | 24 × 4 B | 4.8 MB | neighbour index (24 bits) + similarity (8 bits) |
| `albumvec.i8` | 64 B per album | ~0.3 MB | mean embedding per album |
| `ids.bin` | 48 B | 2.4 MB | recording, artist and release-group MBIDs (used by sync, not by the daily job) |
| `styles.txt` | — | ~10 KB | the 400 style names |

Total ≈ 14 MB for 50k tracks. The player reads these files and never writes them.

**Fallback on the player.** If a track has no sidecar row (copied from another computer), compute bliss-style features on the device while charging:
- Decode three 10 s windows, FFT-based spectral statistics, tempo and chroma.
- Estimated ~1–2 s per track on the X1000, so ~3–6 h for 10k tracks; whole-track analysis would be several times slower.
- Store as a separate 23-d int8 table. Such tracks join mixes through artist/album/tag links and this weaker vector until the companion next runs.
- bliss-rs is GPL-3.0; linking it makes the player firmware GPL-3.0. A clean reimplementation of the same public features avoids that if it matters.

### Gaps
- **Newer small models (2025–2026):** none beyond MuQ (Jan 2025) was found; this was not searched exhaustively.
- **MAEST embedding size** (believed 768-d) and **Discogs-EffNet file size** were not confirmed.
- The Essentia classifier heads for mood, danceability and arousal/valence are believed to be on the same models page, but the fetch covered only the first part of the page.
- The exact mel front-end parameters for Discogs-EffNet were not confirmed; read them from the model JSON.
- `tract` (pure-Rust ONNX) was not checked this session; `ort` with Core ML was.
- No benchmark was found for the X1000 (DMIPS, CoreMark, FLAC decode speed, FFT speed). **All player timings in these notes are estimates and need a spike on real hardware.**
- No published measurement of PCA + int8 loss on *music* embeddings was found; the quantization figures are from text-retrieval benchmarks.

---

## 6. Existing open-source systems to learn from or reuse

### Takeaway
Reuse **Essentia's models** (weights only) and **Troi's ideas** for local-collection playlists; study **AudioMuse-AI** for storage and feature ideas; treat **bliss-rs** as the reference for a DSP-only fallback and for metric learning. None can run on the player as-is.

### Cited Findings
- **bliss-rs / blissify:** Rust; GPL-3.0; 23 DSP features; FFmpeg or Symphonia decoding; a library module that stores analyses in SQLite; Euclidean and cosine distance plus a Mahalanobis distance whose matrix comes from the separate `bliss-metric-learning` project; `blissify` is the MPD reference implementation. — [bliss-rs repo](https://github.com/Polochon-street/bliss-rs); [docs.rs](https://docs.rs/bliss-audio/latest/bliss_audio/)
- **AudioMuse-AI:** AGPL-3.0; works with Navidrome, Jellyfin, LMS/Lyrion, Emby and Plex. Features: clustering playlists; similar songs with duplicate filtering and artist caps; "song path" (interpolate between two songs, linear or spherical, and pick the nearest track at each step); "sonic fingerprint" (weighted average of top-played embeddings, 30-day half-life); "alchemy" (add and subtract centroids, then sample with a softmax temperature); int8 IVF index with float re-rank. — [AudioMuse-AI repo](https://github.com/NeptuneHub/AudioMuse-AI); [algorithm page](https://neptunehub.github.io/AudioMuse-AI/ALGORITHM)
- **Plexamp sonic analysis** (2021 sources): a neural network analyses the library; TechCrunch reported around 50 parameters per item, weighted; features include Sonically Similar, Track Radio and Album Radio; analysis needs Plex Pass and, at the time, did not support ARM CPUs. — [TechCrunch 2021](https://techcrunch.com/2021/08/12/plexs-new-feature-matches-your-sonically-similar-music-to-make-playlists); [Plex blog](https://www.plex.tv/en-au/blog/super-sonic-get-closer-to-your-music-in-plexamp/)
- **Troi (MetaBrainz):** a pipeline of "patches" that outputs JSPF playlists. It generates ListenBrainz's Weekly Jams and weekly discovery playlists. Its Content Resolver maps MBID playlists to local files by MBID, metadata and fuzzy matching. "LB Radio Local" prefers files in the local collection, and "periodic-jams local" is described as tuned for local libraries. It scans disk or a Subsonic server and needs metadata downloaded from ListenBrainz first. — [Troi repo](https://github.com/metabrainz/troi-recommendation-playground)
- **AcousticBrainz:** the final dumps are dated 2022-07-06 and cover 29,460,584 submissions as low-level and high-level JSON in 30 zstd archives. MetaBrainz stopped the project because it no longer wanted to promote the data as accurate. A de-duplicated dump (~7 M recordings) was promised. — [AcousticBrainz download page](https://acousticbrainz.org/download)

### Inferences
- **bliss-rs:** the most relevant Rust code, but its 23 features carry tempo, brightness, loudness and harmony and almost no timbre or genre. Use it as the DSP fallback and borrow its metric-learning idea later: learn a diagonal weighting of the DSP features from the user's own co-play data.
- **AudioMuse-AI:** not reusable (Python, server-class), but three ideas are worth copying: int8 storage with exact re-rank of a shortlist; "song path" as a *Bridge* playlist between two mixes; and add/subtract centroids for "more like A, less like B".
- **Troi:** the best model for the discovery side. Its three-step local matching (MBID → metadata → fuzzy) is exactly what the companion needs for both "filter out owned" and history import. Running Troi itself (Python) inside the companion is an option for a prototype before porting to Rust.
- **AcousticBrainz dumps:** not worth it. The data is frozen at 2022, covers only submitted recordings, is very large, and its own maintainers distrust the high-level labels. Local analysis on the Mac is cheaper and covers every file.
- **Plexamp:** confirms the product shape (one space for tracks, albums and artists; radio from a seed) but gives no reusable detail.

### Gaps
- Navidrome/Jellyfin plugins, beets plugins and Music Assistant were not researched individually; AudioMuse-AI is the main sonic-analysis add-on for those servers.
- Whether the de-duplicated AcousticBrainz dump was ever published was not confirmed.
- Nothing newer than 2021 was found on how Plex's sonic analysis works.
- Troi's last commit date was not checked, so its 2026 maintenance status is unconfirmed.

---

## 7. On-player compute and memory: what runs where, how fast, and in how much RAM? (Includes the mix-building algorithm.)

### Takeaway
Everything the player must do daily fits in roughly 5–15 seconds and about 2.5 MB of heap, provided vectors live in flat fixed-width files that are scanned sequentially, and the heavy work (embeddings, neighbour graph, discovery) is done on the Mac. Use integer dot products for the library scan and ordinary `f32` elsewhere.

### Cited Findings
- The X1000 has 16 KB L1 data cache, 128 KB L2 and a hardware FPU. — [CNX Software](https://www.cnx-software.com/2015/09/22/ingenic-x1000-mips-processor-and-x1000-phoenix-board-target-iot-and-embedded-applications/)
- AudioMuse-AI memory-maps its int8 index files and re-ranks with exact vectors, the same storage pattern recommended here. — [AudioMuse-AI algorithm page](https://neptunehub.github.io/AudioMuse-AI/ALGORITHM)
- Steck's greedy calibrated re-ranking and MMR-style greedy selection are both simple greedy loops over a candidate list. — [Steck slides](https://www.slideshare.net/slideshow/calibrated-recommendations/118205343)

### Inferences

**What runs where**

| Work | Mac companion (at sync) | Player (daily or live) |
|---|---|---|
| Audio decode + neural embedding, style labels, mood scores | ✔ | ✘ |
| Tempo, key, loudness, intro/outro features | ✔ | Fallback only, for tracks with no sidecar |
| PCA, quantization, 24-NN graph, album vectors | ✔ | ✘ |
| MusicBrainz ID lookup, history import | ✔ | ✘ |
| Discovery: API calls, candidate pool, cover art | ✔ | Weekly pick of 30 from the pool |
| Event logging | — | ✔ live |
| Activation, valuation, context tables | — | ✔ daily |
| Clustering | — | ✔ weekly, with daily re-assignment |
| Mix selection and sequencing | — | ✔ daily |
| Skip-aware reorder of the queue tail | — | ✔ live (v2) |
| Evaluation and replay | ✔ (same Rust crate, built for macOS) | Counters on a debug page |

Build `dacos-rec` as a plain Rust library with no OS dependencies, so the identical code runs on the player and in the Mac replay harness.

**Storage: flat files for numbers, a database for text**
- Dense numeric tables are flat files (§5). The scan loop reads 64 KB chunks sequentially, so peak RAM does not depend on library size. If the OS has `mmap`, mapping the file read-only is equivalent and the pages are reclaimable.
- Event log: append-only, 16 bytes per event.
  ```
  track index u32 | start time u32 | listened fraction u8 | end reason + flags u8 |
  context kind u8 | output route + daypart u8 | context id u16 | session id u16
  ```
  100 plays a day for 10 years is 365k events ≈ 5.8 MB. Re-scan it in full every day; no incremental state can be corrupted.
- Keep titles, artist names and paths in whatever the OS uses for library browsing (SQLite is fine). Do not scan vectors through SQLite rows: per-row overhead would turn a 0.1 s scan into seconds.

**Runtime estimates on the X1000 (unmeasured)**

Assumption: 100–200 M scalar int8 multiply-adds per second, and 10 MB/s sequential SD reads.

| Step | Work | Estimate |
|---|---|---|
| Scan event log | 365k events, one `powf` each | 0.5–1 s including I/O |
| One query against the whole library | 50k × 64 = 3.2 M multiply-adds | 20–30 ms compute + ~0.3 s read if not cached |
| Shortlist for 6 clusters | one pass, 8 medoids per cluster: 50k × 48 × 64 = 154 M | 1–2 s |
| Exact taste density on shortlists | 6 × 1500 × 60 seeds × 64 = 35 M | 0.2–0.4 s |
| Album clustering (weekly) | 600² / 2 pairs × 64 = 11.5 M, plus linkage | < 1 s |
| Selection per mix (MMR, caps, calibration) | 50 picks × 1500 candidates × 64 = 4.8 M | ~50 ms each |
| Sequencing per mix (greedy + 2-opt + or-opt, n = 50) | 2,500-entry cost table, tens of passes | < 50 ms each |
| **Daily job total** | | **≈ 5–15 s** |
| Full 24-NN graph for 50k tracks | 50k² × 64 = 1.6 × 10¹¹ | 15–60 min on the player; well under a minute on the Mac |

**Peak RAM for the daily job**

| Item | Size |
|---|---|
| Per-track state (activation, α, β, last play, exposures, cluster, flags): 50k × 16 B | 0.8 MB |
| Album aggregates + album vectors (5k albums) | 0.4 MB |
| Album similarity matrix, 600 × 600 × u8 (weekly only) | 0.36 MB |
| Shortlist vectors and scores, one cluster at a time (1500 × ~80 B) | 0.12 MB |
| Co-play sparse table | 0.13 MB |
| I/O buffers | 0.1–0.25 MB |
| **Heap total** | **≈ 2–2.5 MB** |
| Optional `mmap` of `vec64.i8` (reclaimable) | 3.2 MB |

This is inside the 8–10 MB target with room to spare, and the job can run while music plays.

**Fixed-point rules**
- Embedding dot products: `i8 × i8` accumulated in `i32` (maximum 64 × 127² ≈ 1.03 M, no overflow). Because vectors are unit-length before quantization, the dot product is cosine times a constant.
- Everything touching fewer than ~100k values a day (activation, Beta parameters, sequencing costs) can use `f32`; the chip has an FPU.
- All randomness comes from a small PRNG seeded with `hash(date, slot, track index)`, so a regenerated mix is identical.

**Mix building (replaces §3.3 of the existing design)**

```
for each cluster c, largest activation mass first:
  seeds   = top 60 tracks of c by exp(B)                     # a_s = normalised exp(B)
  medoids = 8 representative seeds (farthest-point sampling)
  shortlist = 1500 library tracks with the highest max-cosine to any medoid,
              minus hidden tracks, tracks played < 24 h ago, tracks used by an earlier mix
  taste(t)  = Σ_s a_s · exp(κ · (cos(v_t, v_s) − 1)),   κ ≈ 8   # kernel density, not centroid distance

  pools:
    Familiar   : B(t) above the cluster median               score = taste · exp(B/T) · q
    Rediscover : ≥ 3 exposures, q ≥ 0.6, last play > 60 d    score = taste · q̃ · staleness
    Unheard    : < 2 exposures                               score = taste · q̃
        (q̃ = Thompson sample from Beta(α, β); staleness rises to 1 at 180 d)

  quotas (Adventurousness slider): default 55% Familiar / 20% Rediscover / 25% Unheard
  pick 50, pool by pool:
      argmax [ score + τ·Gumbel(seed) − 0.3·max cosine to already-picked − λ·ΔKL(sub-style) ]
      caps: ≤ max(3, 15% of mix) per artist, ≤ 2 per album
      freshness: ≤ 40% overlap with this slot's last 3 mixes
  record a reason code and reference track for every pick (§9)
  order (below)
```

Why these changes:
- *Kernel density instead of centroid distance* follows the actual shape of the taste and stops the same "average" tracks winning every day.
- *Three pools with quotas* replace one weighted sum whose terms (`0.45·sim + 0.35·familiar + 0.20·rediscover`) are not on comparable scales.
- *Gumbel noise seeded by date* gives daily variety while staying reproducible; a plain argmax returns nearly the same list every day.
- *Calibration term* keeps sub-styles in proportion to how much of each you play (sub-styles come from one extra dendrogram cut, §4).

**Sequencing**

```
cost(a → b) = 0.40·(1 − cos(v_a, v_b))
            + 0.20·tempo_dist(outro_a, intro_b)      # half/double time allowed, as in the existing design
            + 0.15·|energy_out_a − energy_in_b|
            + 0.10·camelot_dist(a, b)
            + 0.15·|energy_b − arc(position_b)|      # target energy curve
hard rules: same artist at least 4 positions apart; never 3 Unheard tracks in a row;
            first 3 tracks are top-activation anchors
method:     greedy chain → 2-opt → or-opt (move single tracks), n = 50
```

- Use *outro → intro* features: a transition is heard at the boundary, not on whole-track averages.
- Add a *target energy arc* (gentle rise to about two-thirds, then ease off). Pure smoothness minimisation groups near-identical tracks together and makes a mix drift in one direction.
- *Lower the key weight* (0.25 → 0.10). Harmonic mixing matters for beat-matched crossfades; with a gap between full tracks, key compatibility is a weak effect. Raise it only if a crossfade feature is added.
- The cost is now asymmetric, so add or-opt moves; 2-opt alone assumes reversing a segment is free.
- Have the companion flag gapless-continuous track pairs (no silence at the boundary, e.g. live albums, classical movements) and never split them.

**Live adaptation (v2).** After two consecutive skips, reorder only the unplayed tail: move Familiar tracks forward, and push back tracks by the skipped artists and near neighbours (cosine > 0.8) of the skipped tracks. Fifty tracks make this instant.

### Gaps
- Every timing above is an estimate. First spike on hardware: measure int8 dot-product throughput and SD sequential read speed; both set the whole budget.
- Whether DACOS has `mmap` and a file system page cache depends on OS decisions outside this research strand; the design works either way.
- Rust toolchain support for the MIPS target, and SQLite's footprint on it, were not researched here.
- The sequencing weights and the energy-arc shape are judgment calls with no cited evidence; they can only be evaluated by listening and by alternate-day tests.

---

## 8. Discovery without Wi-Fi: service status in 2026 and which architecture to choose

### Takeaway
Choose **(a) discovery in the Mac companion at sync time**, extended so the Mac writes a *pool* of several hundred candidates and the player picks 30 a week from it. ListenBrainz is the main source and now needs a (free) user token for LB Radio. Spotify is unusable for discovery. Phone-over-BLE and a full offline graph pack are not worth their cost for one developer.

### Cited Findings

**ListenBrainz / MetaBrainz**
- Each client application must make no more than one API call per second; responses carry `X-RateLimit-Limit`, `-Remaining`, `-Reset-In` and `-Reset` headers; exceeding the limit returns 429; requests with a valid user token may get higher limits. — [ListenBrainz API docs](https://listenbrainz.readthedocs.io/en/latest/users/api/)
- All requests must send a User-Agent of the form `Application name/<version> ( contact-url or email )`; requests without one may be blocked without notice. — [ListenBrainz API docs](https://listenbrainz.readthedocs.io/en/latest/users/api/)
- **Since 11 Dec 2025, LB Radio requires login and API users must send the Authorization header.** The `/metadata/lookup` endpoints also require a token, and the Labs `mbid-mapping` endpoints were removed. The reason given was AI scrapers overloading the service. — [MetaBrainz blog](https://blog.metabrainz.org/2025/12/11/we-cant-have-nice-things-because-of-ai-scrapers/)
- LB Radio endpoints: `GET /1/lb-radio/artist/(seed_artist_mbid)` with `mode` (easy/medium/hard), `max_similar_artists`, `max_recordings_per_artist`, `pop_begin`, `pop_end`, returning per similar artist a list of `recording_mbid`, `similar_artist_mbid`, `similar_artist_name`, `total_listen_count`; and `GET /1/lb-radio/tags` with `tag`, `operator`, `pop_begin`, `pop_end`, `count`. The reference page itself still does not mention the token. — [ListenBrainz core API](https://listenbrainz.readthedocs.io/en/latest/users/api/core.html)
- `GET /1/explore/lb-radio` takes a `prompt` and a `mode`. `GET /1/explore/fresh-releases/` takes `release_date`, `days` (max 90), `sort`, `past`, `future`. `GET /1/user/(user)/fresh_releases` gives per-user fresh releases. — [ListenBrainz misc API](https://listenbrainz.readthedocs.io/en/latest/users/api/misc.html)
- `GET /1/cf/recommendation/user/(user)/recording` returns collaborative-filtering recommendations, returns 204 until they have been generated, and is marked experimental. — [ListenBrainz recommendation API](https://listenbrainz.readthedocs.io/en/latest/users/api/recommendation.html)
- The Labs API has a `similar-artists` endpoint taking `artist_mbids` and an `algorithm` string; six session-based algorithm variants are listed. — [ListenBrainz Labs](https://labs.api.listenbrainz.org/similar-artists)
- MetaBrainz's derived dumps are the canonical MusicBrainz data (CC0, zstd CSV, twice a month) and MLHD+ (non-commercial only). **No artist- or recording-similarity dump is offered.** Downloads go through a signup page. — [MetaBrainz derived dumps](https://metabrainz.org/datasets/derived-dumps)
- ListenBrainz publishes full listen dumps roughly twice a month, with incrementals between. — [ListenBrainz dump docs](https://listenbrainz.readthedocs.io/en/latest/users/listenbrainz-dumps.html)

**Spotify**
- In November 2024 Spotify removed access to recommendations, audio features and audio analysis for apps with limited access. — [TechCrunch, Nov 2024](https://techcrunch.com/2024/11/27/spotify-cuts-developer-access-to-several-of-its-recommendation-features)
- In February 2026 Development Mode began requiring a Premium account for the app owner, one Client ID per developer and at most five authorized users, with a reduced endpoint set (new apps from 11 Feb, existing apps from 9 Mar). — [Spotify developer blog](https://developer.spotify.com/blog/2026-02-06-update-on-developer-access-and-platform-security); [TechCrunch, Feb 2026](https://techcrunch.com/2026/02/06/spotify-changes-developer-mode-api-to-require-premium-accounts-limits-test-users/)
- The February 2026 migration guide removes, among others, Get Artist's Top Tracks, Get New Releases, browse categories and the `popularity` fields. Search, Get Track, Get Artist, Get User's Top Items and Get Recently Played remain. Track and album `external_ids` were removed and then restored. — [Spotify migration guide](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide)
- In December 2026 Development Mode was renamed the **Personal** tier (hobby, non-commercial) and Extended Quota the **Business** tier (registered business, verification; the 250k-user requirement was dropped). The batch "Get Several …" endpoints and some fields were restored on Personal. The changelog does not mention recommendations, audio features or related artists. — [Spotify changelog, Dec 2026](https://developer.spotify.com/documentation/web-api/references/changes/december-2026)

**Other services**
- Last.fm API data may be used for non-commercial purposes only; commercial use needs a separate agreement; the intro page asks for reasonable use with no numeric cap stated there. — [Last.fm API terms](https://www.last.fm/api/tos); [Last.fm API intro](https://www.last.fm/api/intro)
- Discogs allows 60 authenticated or 25 unauthenticated requests per minute and requires a unique User-Agent. — [Discogs API docs](https://www.discogs.com/developers)
- The iTunes Search API is limited to about 20 calls per minute, and Apple says previews and artwork may be used only to promote store content. — [Apple iTunes Search API docs](https://developer.apple.com/library/archive/documentation/AudioVideo/Conceptual/iTuneSearchAPI/Searching.html)
- Deezer's public API is reported by secondary sources as about 50 requests per 5 seconds per IP, signalling overage with HTTP 200 and error code 4. — [musicapi.com overview](https://musicapi.com/blog/rate-limiting-music-apis-handle-throttling-streaming-services)

### Inferences

**Corrections to the existing design doc**
- "Option A: anonymous, no account" is no longer possible for LB Radio. The user needs a free ListenBrainz account and token. Having an account does not require submitting listens.
- The Wi-Fi scheduling code (§4.1 of the doc) is moot; the trigger becomes "a sync happened and the pool is older than 7 days or nearly used up".
- The Spotify row should be updated: beyond the 2024 removals, 2026 added a Premium requirement and removed popularity and top-tracks. Spotify remains useful only for importing the owner's own history (§10).

**Comparison**

| Design | Pros | Cons | Verdict |
|---|---|---|---|
| **(a) Mac companion at sync** | Full network, CPU and RAM; plain HTTPS; can embed previews; can show the wishlist with clickable buy links on the Mac | Discovery refreshes only when the user syncs | **Recommended**, with a candidate pool so the player stays fresh between syncs |
| (b) Phone companion over BLE | Could refresh anywhere | Needs a phone app, a BLE file-transfer protocol at tens of kB/s, background-execution workarounds, and a BLE peripheral stack on the player | Not for v0–v2. Possible later for clock sync and listen upload |
| (c) Offline similarity graph pack | Maximum privacy; no accounts | No official similarity dump exists; building one means crawling the Labs API at 1 request/s or recomputing from the listen dumps, then hosting it | Not as a global pack. Its useful core, a *personal* slice of the graph, is produced by (a) anyway |

**Recommended pipeline (`dacos-sync discover`, on the Mac)**

1. **Read back from the SD card:** the event log, the wishlist, dismissed items and the current cluster table.
2. **Seeds:** top 40 artists by activation, with at least 4 per cluster so small tastes are represented.
3. **Candidates:**
   - Labs `similar-artists` and LB Radio artist mode for each seed ("fans of X also play").
   - LB Radio tag mode with each cluster's top styles.
   - *Album gaps:* MusicBrainz release groups by owned top artists that are not in the library.
   - *Fresh releases:* one call to `/1/explore/fresh-releases/` for the last 90 days, intersected locally with owned and similar artists. This reveals nothing about the library.
   - *Optional account mode:* the companion submits the player's listens to ListenBrainz, then fetches CF recommendations and the user's weekly playlists. This is the only route to real collaborative filtering; listens on ListenBrainz are public.
4. **Filter:** owned (MBID → normalised artist + title → fuzzy), hidden, dismissed, shown in the last 8 weeks.
5. **Score (float, on the Mac):**
   ```
   score(c) = Σ_seeds a_seed · sim_LB(seed, artist(c))             # co-listening evidence
            · (1 + 0.3·ln(number of distinct supporting seeds))    # agreed by several seeds
            + 0.3 · style_match(c, cluster)
            + 0.3 · taste(c)                                       # only if a preview was embedded
            − 0.2 · popularity_percentile(c)                       # from total_listen_count
            − 1.0 · near_dismissed(c)
   ```
6. **Write a pool of 300–600 candidates** to `/.dacos/discover/pool.bin`: metadata, reason (seed artist and source), cluster, score, link payload, an optional 64-d vector, and cover art pre-converted to the player's display format.
7. **On the player, weekly:** pick 30 unseen items from the pool, re-weighted by *current* cluster activation. Allocate slots across clusters in proportion to the square root of listening share (so small tastes get room), with at most 2 per artist and at least 60% new artists. A 500-item pool lasts 16 weeks without a sync.
8. **Feedback** (save, dismiss, "get it") is logged on the card and read at the next sync.

**Further recommendations**
- *Make the album the unit of discovery.* People buying FLAC buy albums. Show an album with one representative track and the reason.
- *Suggested mix of the 30:* about 60% new artists, 25% missing albums by owned artists, 15% fresh releases.
- *Budget:* roughly 40 seeds × 2 calls + 100 release-group lookups + a few hundred cover fetches ≈ 3–5 minutes at one call per second, in the background while files copy. Cache similar-artist results for 30 days so later syncs take seconds.
- *QR target:* a MusicBrainz release-group URL or a store search URL chosen in Settings. The Mac companion should also list the wishlist with clickable links, which is easier than scanning codes.
- *Preview embedding is optional and needs a terms check.* Apple restricts previews to promoting store content; Deezer's preview terms were not found. If used, embed on the Mac only and store just the 64-d vector.
- *Last.fm `artist.getSimilar`* is a reasonable second source under the non-commercial terms, useful where ListenBrainz data is thin.

### Gaps
- Whether the Labs `similar-artists` endpoint now needs a token is not stated on its page.
- The Dec 2025 blog post says LB Radio needs a token; whether that covers both `/1/lb-radio/*` and `/1/explore/lb-radio` should be tested with a real call.
- A MetaBrainz post from around August 2026 about blocking clients by User-Agent is referenced in an [Emby forum thread](https://emby.media/community/topic/149365-problem-with-metabrainzmusicbrainz-temp-bans/) but could not be opened. Send a proper User-Agent regardless.
- Not re-checked this session (believed stable): MusicBrainz API limit of about one request per second ([rate-limiting page](https://musicbrainz.org/doc/MusicBrainz_API/Rate_Limiting)); Cover Art Archive limits; AcoustID limits and non-commercial terms; Last.fm numeric limits (the terms page returned HTTP 402 to the fetcher, so the terms above come from search excerpts).
- Bandcamp: no public discovery or search API is known; this was not verified. Plan on plain search URLs.
- Sparse ListenBrainz similarity data for obscure artists was reported in community threads; coverage for this owner's library is unknown until tried.
- Deezer limits come from secondary sources; one of them contradicts the others (50 per second versus 50 per 5 seconds).
- Size of the full ListenBrainz listen dump, and therefore the true cost of option (c), was not found.

---

## 9. Explainability, cold start, feedback loops and filter bubbles, privacy

### Takeaway
Store a reason code with every pick; it costs four bytes and makes both mixes and Discover explainable. Cold start is solved mainly by importing existing history and by library structure. Feedback loops are controlled by discounting plays the recommender caused, a fixed exploration quota, and calibration against *intentional* listening.

### Cited Findings
- Spotify's bandit learns which *explanation* works for each user as well as which content; explanations are part of what is optimised. — [McInerney et al. summary](https://jamesmc.com/blog/2018/10/1/explore-exploit-explain)
- ACT-R repeat-only models recommend nothing new; REACTA narrowed the gap by predicting activation for unheard tracks from audio, moving repetition bias from 1.48 to 0.09 relative to ground truth. — [Tran et al., RecSys 2025](https://arxiv.org/abs/2507.17356)
- Deezer handles new users by assigning them to clusters built from other signals; it handles moods with audio analysis plus curation. — [Briand et al.](https://arxiv.org/abs/2106.03819); [Flow Moods](https://arxiv.org/abs/2207.11229)
- Calibration keeps a user's smaller interests represented in proportion rather than letting the main interest crowd them out. — [Steck, RecSys 2018](https://dl.acm.org/doi/10.1145/3240323.3240372)
- LB Radio's similar-artist data is session-based (artists heard in the same listening sessions), and its responses carry `similar_artist_name`. — [ListenBrainz Labs](https://labs.api.listenbrainz.org/similar-artists); [ListenBrainz core API](https://listenbrainz.readthedocs.io/en/latest/users/api/core.html)
- Listens submitted to a ListenBrainz account are included in the public listen dumps. — [ListenBrainz dump docs](https://listenbrainz.readthedocs.io/en/latest/users/listenbrainz-dumps.html)

### Inferences

**Explainability.** Store `(reason code u8, reference id u24)` per mix track and per suggestion.

| Code | Text shown | Reference |
|---|---|---|
| FAMILIAR | "On repeat lately" | — |
| REDISCOVER | "You played this a lot in March 2025" | month of peak plays |
| UNHEARD_ARTIST | "Unplayed, from an artist you play a lot" | artist |
| UNHEARD_SIMILAR | "Sounds like *track*" | the seed with the largest term in `taste(t)` |
| COPLAY | "You often play this with *track*" | co-play partner |
| DISCOVER_SIMILAR | "Fans of *artist* also play this" | seed artist with the largest contribution |
| DISCOVER_GAP | "An album by *artist* you don't have" | artist |
| DISCOVER_FRESH | "New release from *artist*" | artist |

The reference falls out of the scoring loop (an argmax), so explanations are faithful to the computation rather than decorative.

**Cold start**
- *No history at all:* import it (§10); imported events count at half weight. Failing that, "Library Mixes": cluster the whole library at album level with uniform weights and show the six largest clusters.
- *Ownership is a signal:* tracks added in the last 30 days get an activation bonus that decays, plus a "New in your library" shelf.
- *New tracks:* enter the Unheard pool with a prior from album → artist → audio neighbours (§3). Thompson sampling gives them a fair first try.
- *Switch-over:* move from Library Mixes to personal mixes after about 30 completed plays, cluster by cluster rather than all at once.

**Feedback loops and filter bubbles**
1. *Discount recommender-caused plays.* A completion by auto-advance inside a mix counts 0.5; a track the user chose counts 1.0. Otherwise the system rewards itself for its own choices.
2. *Fixed exploration floor.* Never less than 15% Unheard per mix, whatever the slider or bandit says.
3. *Calibrate to intentional listening.* Compute cluster shares from manual plays only, so a mix that plays in the background for hours does not inflate its own cluster.
4. *Exposure caps.* A track appears in mixes on at most 2 of the last 7 days unless it is in the top activation decile.
5. *Small tastes survive.* The 8% mass rule and square-root slot allocation keep minority clusters alive in both mixes and Discover.
6. *Passive listening guard.* After 90 minutes with no button press, record completions at reduced weight; the user may not be listening.
7. *User controls:* "not for this mix", hide artist, an Adventurousness slider, and a reset per cluster.

**Privacy**

| Mode | Leaves the Mac | Stays local |
|---|---|---|
| Default (LB token, no listen submission) | Seed artist MBIDs, style tags, a User-Agent, the token | Play history, library contents, timestamps |
| Account mode (opt-in) | The above plus submitted listens, which are public on ListenBrainz | Unplayed library contents |
| Offline | Nothing | Everything; Daily Mixes are unaffected, Discover just stops refreshing |

- The player itself never talks to the network, so nothing can leak from the device.
- Spread seed requests over the session and include a few non-seed artists if seed lists are considered sensitive; seeds tied to a token are attributable to the account.
- Keep imported third-party history in the companion's data folder on the Mac; the SD card needs only the derived events.

### Gaps
- No user research was found on which explanation wording works for a single-user offline player.
- The passive-listening threshold (90 minutes) and exposure caps are proposals to be tuned.
- The Spotify diversity study (Anderson et al., 2020), which would support the filter-bubble measures, was not re-read.

---

## 10. Evaluation that one developer can run

### Takeaway
Use offline replay as a regression test and to fit a few parameters, not as proof of quality. Judge quality online with **interleaving inside a mix** for selection changes and **randomised alternate days** for sequencing changes. Plan on weeks, not days: one listener produces little data.

### Cited Findings
- Spotify's extended streaming history includes, per stream, `ms_played`, `reason_end` (e.g. track finished, next button), `shuffle`, `skipped` and `spotify_track_uri`; full field definitions are in the "Read Me First" file of the export. — [Spotify: Understanding your data](https://support.spotify.com/us/article/understanding-your-data/)
- Some records in the export have null track URIs and metadata; one user reported over 7,000. — [Spotify community thread](https://community.spotify.com/t5/Other-Podcasts-Partners-etc/Extended-Streaming-History-missing-track-metadata/td-p/6269152)
- Spotify's Web API still offers Get Track and search, and `external_ids` (which carry the ISRC) were restored after being removed in February 2026. — [Spotify migration guide](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide)
- Apple's privacy export (Apple Media Services, up to 7 days) contains a Play Activity file with timestamps, play duration and end reason. Sources disagree on whether the artist name is always present; a Daily Tracks file lists "Artist - Song" per day. These are secondary sources. — [Listenality guide](https://listenality.com/guides/full-apple-music-listening-history); [apple-csv-to-lastfm README](https://github.com/mariolopjr/apple-csv-to-lastfm/blob/main/README.md)
- Troi's content resolver matches global identifiers to local files by MBID, then metadata, then fuzzy metadata. — [Troi repo](https://github.com/metabrainz/troi-recommendation-playground)
- In the ACT-R study, MostRecent (0.1017) and plain base-level activation (0.1038) were strong baselines for R-precision; noise scored 0.0400. — [Reiter-Haas et al.](https://arxiv.org/abs/2108.02138)
- Spotify's bandit work relied on counterfactual evaluation with propensities to approximate online metrics offline, because logged data reflects the policy that produced it. — [McInerney et al. summary](https://jamesmc.com/blog/2018/10/1/explore-exploit-explain)

### Inferences

**Importing history (companion, `dacos-sync import`)**

| Source | What it gives | Limits |
|---|---|---|
| Spotify extended history | Timestamps, ms played, end reason, shuffle, skip flag | Policy was Spotify's; some null rows; delivery takes time |
| Last.fm / ListenBrainz scrobbles | Timestamps of plays; MBIDs sometimes | Positives only: no skips, no listen duration |
| Apple Play Activity | Timestamps, duration, end reason | Artist field may be missing |
| Music.app library | Play count, skip count, last played (aggregates) | No event times; treat as one pseudo-event at "last played" |

Mapping to local files, in order:
1. Spotify URI → ISRC (Web API `external_ids`) → ISRC tag in the local file, or MusicBrainz ISRC lookup → recording MBID tag.
2. Normalised artist + title, with duration within ±3 s.
3. Fuzzy match on artist + title.
4. Unmatched events become "ghost" plays: they still feed artist-level activation and are the ground truth for evaluating Discover (music played but not owned).

Report the match rate; below ~60% the replay results mean little.

**Offline replay**

```
for each day D in the last 12 months of history (weekly steps are enough):
    fit everything on events before D
    generate the mixes for D
    compare with what was actually played in D .. D+7
```

- *Metrics:* recall@50 and NDCG of mix tracks against the next 7 days; the same at artist level (less sparse).
- *Baselines that must be beaten:* random from library; all-time top played; most recent; ACT-R activation alone; artist-popularity sampling.
- *Valuation check without counterfactuals:* for tracks that *were* played after D, compare predicted completion probability `q` with what happened (log-loss, calibration plot). This directly tests the skip model.
- *Structural metrics (no ground truth needed):* intra-list diversity (mean pairwise cosine distance), artist entropy, share per pool, library coverage over 90 days, and **mix stability** (Jaccard overlap of each slot's artist set from day to day; fraction of days a slot keeps its style name).

**Pitfalls**
- *The log was produced by a different policy.* Replay rewards imitating the past. Unheard tracks can almost never score, so recall@k will always favour the Familiar pool. Do not tune the pool quotas on replay.
- *Exposure bias.* A track absent from the next 7 days was not necessarily unwanted; it may never have been offered.
- *Skips are not portable.* A skip in a Spotify editorial playlist is not a skip in your own mix. Use imported skips at reduced weight.
- *Leakage.* Fit the PCA basis, clusters and all priors only on data before D.
- Therefore use replay for: catching regressions, fitting `d`, sanity-checking the valuation model, and stability. Use online tests for everything about taste.

**Online tests with one listener**
- *Power:* to detect a skip-rate change from 25% to 20% at 80% power needs about 1,100 track presentations per arm. At ~40 mix tracks a day that is roughly 8 weeks of alternating days, and skips within a session are correlated, so more in practice.
- *Interleaving for selection changes (preferred):* build each mix by alternately drafting from variant A's and variant B's rankings, tag each track with its variant, and compare completion per variant within the same sessions. Mood and context cancel out, so far fewer plays are needed.
- *Randomised alternate days for whole-list changes* (sequencing, arc, quotas): assign days in random blocks of two so that weekday effects do not line up with one variant.
- *Change one thing at a time,* and log the variant id in every event.

**Metrics that matter, in priority order**
1. Context-weighted early-skip rate inside mixes, overall and per pool. Target from the existing doc: under 25% after two weeks.
2. Completion rate and "tracks played before leaving the mix".
3. Share of listening time spent in mixes versus manual plays.
4. Unheard-pool completion rate: is exploration finding good music?
5. Library coverage and mix stability.
6. Discover: save rate, and "acquired" rate (a suggested album later appears in the library).

Recall@k belongs to replay only.

**Tooling:** the companion copies the event log to the Mac at each sync; `dacos-rec replay` and `dacos-rec report` run the same crate natively and print the tables above. The player's debug page shows only rolling counters.

### Gaps
- Interleaving methods (team-draft interleaving and its sample-efficiency claims) come from the web-search literature and were not re-verified this session.
- Exact Last.fm and ListenBrainz export formats and the Music.app XML fields were not confirmed.
- How long Spotify takes to deliver the extended export was not confirmed.
- The power calculation assumes independent presentations; the real requirement is higher and unknown.

---

## 11. Prioritised roadmap

### Takeaway
Ship logging, activation/valuation and the replay harness first; they need no audio analysis and everything else depends on them. Add companion-computed audio features next, then graph, bandit and discovery work.

### Cited Findings
- Frequency-and-recency activation alone is a strong predictor of relistening, and adding co-occurrence improves it modestly. — [Reiter-Haas et al.](https://arxiv.org/abs/2108.02138)
- Essentia's models are available as ONNX under CC BY-NC-SA 4.0, and `ort` supports Core ML on macOS. — [Essentia models](https://essentia.upf.edu/models.html); [ort source](https://docs.rs/crate/ort/latest/source/src/ep/coreml.rs)
- LB Radio and related endpoints are available with a user token at one call per second. — [MetaBrainz blog](https://blog.metabrainz.org/2025/12/11/we-cant-have-nice-things-because-of-ai-scrapers/); [ListenBrainz API docs](https://listenbrainz.readthedocs.io/en/latest/users/api/)

### Inferences

**v0: tags and play history only (no audio analysis)**

| Piece | Content |
|---|---|
| Event log | 16-byte append-only records with end reason, context, output route, variant id. **Build this first; data lost now cannot be recovered.** |
| Affinity | ACT-R activation (d = 0.5) + hierarchical Beta valuation + context-weighted skips + satiation |
| Similarity | Metadata only: same album 1.0, same artist 0.8, shared genre tag 0.3, same decade 0.1 |
| Clustering | Agglomerative over artists or albums on genre tags (+ co-play when available); weekly; hysteresis; permutation matching |
| Mixes | Three pools with quotas, artist/album caps, Gumbel sampling, reason codes; ordering by artist spacing and anchors only |
| Companion | History import, MusicBrainz ID and genre lookup, clock set, `replay` and `report` |
| Cold start | Library Mixes by genre; recently-added bonus |
| Done when | Replay beats the random, top-played and most-recent baselines on artist-level recall; daily job < 15 s and < 3 MB on real hardware |

**v1: companion-computed audio features**

| Piece | Content |
|---|---|
| Analyzer | Discogs-EffNet via `ort`; DSP features; golden test against Essentia; float cache on the Mac |
| Sidecars | `vec64.i8`, `feat.bin`, `knn.bin`, `albumvec.i8`, style labels |
| Similarity and clustering | Blended audio + style + co-play; mixes named from styles |
| Mixes | Kernel-density taste, MMR, calibration on sub-styles, outro→intro sequencing with an energy arc, gapless-pair protection |
| Unheard priors | Neighbour-averaged valuation for never-played tracks |
| Fallback | Bliss-style DSP on the player for tracks without sidecars |
| Extras | Track Radio and Album Radio from the neighbour graph; "Bridge" playlist between two mixes |
| Done when | int8-64 recall@20 against float-1280 ≥ 0.85; skip rate in mixes < 25% over two weeks; slot names stable on > 80% of days |

**v2: graph, bandits, discovery**

| Piece | Content |
|---|---|
| Co-play | Sparse track edges and album-level PMI added to the similarity blend |
| Bandits | Thompson sampling on pool quotas, on per-cluster daypart ordering, and on explanation style; exploration floor of 15% |
| Live adaptation | Skip-aware reorder of the unplayed tail |
| Context | "Right now" shelf from daypart and output route |
| Discovery | Companion pipeline with a 300–600-item pool; weekly pick on the player; album-level suggestions; wishlist round trip; optional ListenBrainz account mode |
| Evaluation | Interleaving harness with variant ids; weekly report |
| Done when | Unheard-pool completion within 10 points of Familiar; Discover save rate tracked for 8 weeks; one interleaved experiment completed end to end |

**Later, only if wanted:** CLAP text search computed on the Mac; mood shelves from classifier heads; phone link for clock sync and listen upload; learned feature weights from co-play (bliss-style metric learning).

**First three spikes, in order**
1. On the player: measure int8 dot-product throughput, SD sequential read speed and event-log scan time. These validate every budget in §7.
2. On the Mac: run Discogs-EffNet through `ort` on 200 tracks, pass the golden test, and measure PCA-64 + int8 neighbour recall.
3. With real exports: import the owner's history, report the match rate, and run the v0 replay against the baselines.

### Gaps
- The acceptance thresholds are proposals; none is backed by a published benchmark for a single-user device.
- Effort estimates were not attempted.
- The roadmap assumes the OS can run a multi-second background job and offers a sequential file API; both depend on decisions in other research strands.
