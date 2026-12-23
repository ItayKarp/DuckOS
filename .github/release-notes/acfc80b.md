feat(ui): A queue with Up Next, and swipes that fill it and skip

The icon at the top right of Now Playing opens the queue. Up Next has the songs you put in by hand; they play first, once each, and then the rest of what you started goes on. Shuffle and loop leave Up Next alone, and starting something else keeps it.

- Swipe right on a song in a list to put it into Up Next. In the queue, swipe left to take a song out, or drag its handle to move it.
- Hold a song or an album to play it next or add it.
- Because a swipe right on a song now adds it, going back from there begins at the left edge of the screen. Where there is no song, a swipe right goes back as before.

Picture: queue_up_next.png | Up Next, in the queue
Picture: sideways_up_next.png | Swipe right to add a song
Picture: queue_carried.png | Drag a song to move it

feat(ui): Skip songs with a swipe on the mini player

Left is the next song and right the one before. Where there is none, it gives a little and comes back, and the music goes on.

Picture: bar_to_the_next_song.png | On its way to the next song

fix(os): DACOS starts itself again when it was read wrong from the card

The program was once read wrong from the card and ran on damaged, which kept the processor busy for a day. DACOS now compares itself with the card every 15 minutes and starts itself again when nobody would notice.

fix(ui): The lowest brightness can still be read

At the bottom of the bar the screen was so dark that it looked like it was off. The bar now begins at a light that can be read. Always-On Song keeps its own low light.

fix(ui): No black picture just before the screen goes off

A black picture was drawn for a moment before the light went out.
