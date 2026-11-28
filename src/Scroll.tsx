import {useEffect, useState} from 'react';
import {call, type Action, type Row, sections, day} from './api';
import {ActivityJournal} from './Activity';
import {Methods} from './Methods';
import {Page} from './Page';
import {Enso} from './Ink';
function Entry({v, act, readonly}: {v: Row; act: Action; readonly: boolean}) {
  const [expanded, show] = useState(false),
    [edit, setEdit] = useState(false),
    [value, set] = useState(v.text),
    [removing, remove] = useState(false);
  return (
    <article className="entry">
      <div className="entry-line">
        <button
          className="entry-title"
          aria-expanded={expanded}
          onClick={() => show(!expanded)}
        >
          {v.text}
        </button>
        {(v.currentConfidence ?? v.confidence) >= 0.5 && (
          <Enso confidence={v.currentConfidence ?? v.confidence} size={27} />
        )}
      </div>
      {expanded && (
        <div className="evidence">
          <p className="small">
            {v.authored ? 'Written by you' : `Evidence on ${v.days} days`} ·{' '}
            {Math.round(100 * (v.currentConfidence ?? v.confidence))}%
            confidence
          </p>
          {v.evidence?.map((e: Row) => (
            <blockquote key={e.id}>
              {e.quote}
              <small>
                {e.source} · {day(e.date)}
              </small>
            </blockquote>
          ))}
          {!readonly &&
            (edit ? (
              <form
                onSubmit={async e => {
                  e.preventDefault();
                  await act('edit', {id: v.id, text: value});
                  setEdit(false);
                }}
              >
                <label>
                  Correct this entry
                  <textarea
                    value={value}
                    onChange={e => set(e.target.value)}
                    required
                  />
                </label>
                <div className="action-row">
                  <button className="primary btn-sm">Save correction</button>
                  <button
                    type="button"
                    className="btn-sm"
                    onClick={() => setEdit(false)}
                  >
                    Cancel
                  </button>
                </div>
              </form>
            ) : (
              <div className="action-row">
                <button
                  className="btn-sm"
                  onClick={() => {
                    set(v.text);
                    setEdit(true);
                  }}
                >
                  Edit
                </button>
                <button className="btn-sm" onClick={() => remove(!removing)}>
                  Remove
                </button>
                {removing && (
                  <button
                    className="btn-danger btn-sm"
                    onClick={() => act('delete', {id: v.id})}
                  >
                    Confirm removal
                  </button>
                )}
              </div>
            ))}
        </div>
      )}
    </article>
  );
}
function DatedNote({n, act}: {n: Row; act: Action}) {
  const [mode, choose] = useState(''),
    [draft, write] = useState(n.text);
  const ended = n.validUntil && new Date(n.validUntil).getTime() <= Date.now();
  return (
    <details>
      <summary>{n.text}</summary>
      <small>
        Since {day(n.validFrom)}
        {n.validUntil && ' · until ' + day(n.validUntil)} · learned{' '}
        {day(n.learnedAt)}
      </small>
      {mode === 'edit' ? (
        <form
          onSubmit={async e => {
            e.preventDefault();
            await act('editNote', {id: n.id, text: draft});
            choose('');
          }}
        >
          <label>
            Correct this memory
            <textarea
              required
              maxLength={320}
              value={draft}
              onChange={e => write(e.target.value)}
            />
          </label>
          <div className="action-row">
            <button className="primary btn-sm">Save correction</button>
            <button
              type="button"
              className="btn-sm"
              onClick={() => choose('')}
            >
              Cancel
            </button>
          </div>
        </form>
      ) : mode === 'delete' ? (
        <div className="action-row">
          <button
            className="btn-danger btn-sm"
            onClick={() => act('deleteNote', {id: n.id})}
          >
            Confirm removal
          </button>
          <button className="btn-sm" onClick={() => choose('')}>
            Cancel
          </button>
        </div>
      ) : (
        <div className="action-row">
          {!ended && (
            <>
              <button className="btn-sm" onClick={() => choose('edit')}>
                Edit
              </button>
              <button
                className="btn-sm"
                onClick={() => act('closeNote', {id: n.id})}
              >
                Not true anymore
              </button>
            </>
          )}
          <button
            className="btn-danger btn-sm"
            onClick={() => choose('delete')}
          >
            Remove
          </button>
        </div>
      )}
    </details>
  );
}
function group(n: Row) {
  if (n.validUntil && new Date(n.validUntil).getTime() <= Date.now())
    return 'Earlier memories';
  if (n.topic.startsWith('person/')) return 'People';
  if (n.topic.startsWith('project/')) return 'Projects';
  return n.topic.includes('preference') ? 'Preferences' : 'Timeline';
}
export function Scroll({
  data,
  act,
  teach,
  readings,
}: {
  data: Row;
  act: Action;
  teach: () => void;
  readings: () => void;
}) {
  const [activityOpen, showActivity] = useState(false);
  const [version, select] = useState(''),
    [past, setPast] = useState<Row[]>([]),
    [adding, add] = useState(false),
    [draft, set] = useState(''),
    [section, choose] = useState('deciding');
  const versions = [...data.versions].reverse();
  const entries = version ? past : data.entries;
  const heldOut = data.reading?.tested || 0;
  const hasScores = data.scores?.some((score: Row) => Number.isInteger(score.grade));
  useEffect(() => {
    let keep = true;
    if (version)
      call('version', {id: version}).then(v => {
        if (keep) setPast(v.entries);
      });
    return () => {
      keep = false;
    };
  }, [version]);
  return (
    <Page
      name="What Beside knows"
      margin={
        <>
          {!version && (
            <button className="primary btn-sm" onClick={() => add(!adding)}>
              {adding ? 'Cancel' : 'Add a preference'}
            </button>
          )}
          <button onClick={teach}>
            {data.firstCorrection ? 'Continue correction' : 'Teach a correction'}
          </button>
        </>
      }
    >
      {!version && data.notes?.length > 0 && (
        <section className="dated-notes">
          <h2>In your words</h2>
          {[
            'People',
            'Projects',
            'Preferences',
            'Timeline',
            'Earlier memories',
          ].map(label => {
            const notes = data.notes.filter((n: Row) => group(n) === label);
            return (
              notes.length > 0 && (
                <section key={label}>
                  <h3>{label}</h3>
                  {notes.map((n: Row) => (
                    <DatedNote key={n.id} n={n} act={act} />
                  ))}
                </section>
              )
            );
          })}
        </section>
      )}
      {!version && (
        <details onToggle={e => showActivity(e.currentTarget.open)}>
          <summary>Activity on this Mac</summary>
          {activityOpen && <ActivityJournal />}
        </details>
      )}
      {versions.length > 1 && (
        <label className="timeline">
          <span>{day(versions[0].date)}</span>
          <input
            aria-label="Memory history"
            type="range"
            min={0}
            max={versions.length}
            value={
              version
                ? versions.findIndex(v => v.id === version)
                : versions.length
            }
            onChange={e => select(versions[+e.target.value]?.id || '')}
          />
          <span>{version ? 'Past' : 'Now'}</span>
        </label>
      )}
      {adding && !version && (
        <form
          className="insert"
          onSubmit={async e => {
            e.preventDefault();
            await act('create', {section, text: draft});
            set('');
            add(false);
          }}
        >
          <label>
            Section
            <select value={section} onChange={e => choose(e.target.value)}>
              {Object.entries(sections).map(([k, x]) => (
                <option key={k} value={k}>
                  {x}
                </option>
              ))}
            </select>
          </label>
          <label>
            Preference or note
            <textarea
              value={draft}
              placeholder="e.g. Keep replies direct and skip filler"
              required
              onChange={e => set(e.target.value)}
              onKeyDown={e => {
                if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && draft.trim()) {
                  e.preventDefault();
                  e.currentTarget.form?.requestSubmit();
                }
              }}
              autoFocus
            />
          </label>
          <button className="primary">Save to Memory</button>
        </form>
      )}
      {!version && data.proposals.length > 0 && (
        <section>
          <h2>Suggested memories</h2>
          {data.proposals.map((v: Row) => (
            <article className="entry" key={v.id}>
              <div className="entry-line">
                <p className="entry-title">{v.text}</p>
                <button
                  className="primary"
                  aria-label="Approve memory"
                  onClick={() => act('stamp', {id: v.id})}
                >
                  Approve
                </button>
              </div>
              <details>
                <summary>Seen across {v.days} days</summary>
                {v.evidence.map((e: Row) => (
                  <blockquote key={e.id}>
                    {e.quote}
                    <small>
                      {e.source} · {day(e.date)}
                    </small>
                  </blockquote>
                ))}
              </details>
              <button
                className="quiet small"
                onClick={() => act('dismiss', {id: v.id})}
              >
                Not me
              </button>
            </article>
          ))}
        </section>
      )}
      {Object.entries(sections).map(([k, name]) => {
        const rows = entries.filter((v: Row) => v.section === k);
        return rows.length ? (
          <section key={k}>
            <h2>{name}</h2>
            {rows.map((v: Row) => (
              <Entry
                v={v}
                key={v.id + version}
                act={act}
                readonly={!!version}
              />
            ))}
          </section>
        ) : null;
      })}
      {!entries.length &&
        !data.proposals.length &&
        !data.notes?.length &&
        !data.skills?.length && (
          <div className="empty">
            <h2>A place for what holds true.</h2>
            <p>
              Add a preference about how you work, or let Beside learn patterns
              from your chats and screens for you to approve.
            </p>
          </div>
        )}
      {!version && (heldOut > 0 || hasScores) && (
        <details>
          <summary>How well Beside guessed</summary>
          {heldOut > 0 && (
            <p>
              Beside hid {heldOut} replies and compared its guesses with your own words.
            </p>
          )}
          <button onClick={readings}>Read the predictions</button>
        </details>
      )}
      {!version && <Methods skills={data.skills} act={act} />}
    </Page>
  );
}
