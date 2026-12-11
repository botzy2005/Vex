import { useState, type ReactNode } from 'react';
import type { MediaSession, Settings } from '../shared/types';
import { MusicIcon } from './icons';
import { EmptyState } from '../shared/ui/primitives';
import { ProgressBar } from './ProgressBar';
import { Transport } from './Transport';
import { Visualizer } from './Visualizer';

export function Artwork({ session, className }: { session: MediaSession | null; className?: string }) {
  return (
    <div className={`artwork ${className ?? ''}`} data-testid="artwork">
      {session?.artworkUrl ? <img src={session.artworkUrl} alt="" draggable={false} /> : <MusicIcon width="45%" height="45%" />}
    </div>
  );
}

export function MusicPanel({
  session,
  music,
  getPos,
  peek,
}: {
  session: MediaSession | null;
  music: Settings['music'];
  getPos: () => number;
  /** Current lyric line, shown between the titles and the progress bar. */
  peek?: ReactNode;
}) {
  const [error, setError] = useState<string | null>(null);

  if (!session) {
    return (
      <EmptyState
        testId="music-empty"
        icon={<MusicIcon />}
        title="Nothing playing"
        body="Play something in Spotify, YouTube Music, a browser tab or any media player."
      />
    );
  }

  // Now-playing row (cover, titles, controls), the lyric stage, then the timeline: the same order as the Lyrics tab,
  // so switching between the two keeps everything in place.
  return (
    <div className="music-panel" data-testid="music-panel" data-art={music.artwork}>
      <div className="np">
        {music.artwork && <Artwork session={session} className="np-art" />}
        <div className="titles">
          <div className="title-row">
            <div className="title" data-testid="track-title" title={session.title}>{session.title}</div>
            {music.visualizer && <Visualizer playing={session.status === 'playing'} />}
          </div>
          <div className="artist" data-testid="track-artist" title={session.artist}>{session.artist}</div>
        </div>
        <Transport session={session} onError={setError} />
      </div>
      <div className="music-stage">{peek}</div>
      <div className="music-foot">
        <ProgressBar session={session} getPos={getPos} onError={setError} />
        {error && <div className="inline-error" role="alert" onAnimationEnd={() => setError(null)}>{error}</div>}
      </div>
    </div>
  );
}
