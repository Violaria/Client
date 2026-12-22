import { useState, type KeyboardEvent } from 'react';
import { supports, type Api } from '../api.ts';
import { AttachedFiles, FilePicker, useAttaching } from '../features/conversation/Attaching.tsx';
import { approvalModeName } from '../features/conversation/approvalMode.ts';
import { Controls } from '../features/models/Controls.tsx';
import { folderName } from '../features/folders/folders.ts';
import { Icon, Menu } from './Menu.tsx';
import { Select } from './Select.tsx';
import type { ApprovalMode } from '@armillary/protocol';
import type { useController } from './useController.ts';
import { RecipePicker } from '../features/recipes/RecipeFace.tsx';

/** Enter sends and Shift+Enter breaks the line, but not where Enter belongs to an input method or to a touch keyboard. */
export function sends(event: KeyboardEvent<HTMLTextAreaElement>) {
  return (
    event.key === 'Enter' &&
    !event.shiftKey &&
    !event.defaultPrevented &&
    !event.nativeEvent.isComposing &&
    matchMedia('(pointer: fine)').matches
  );
}

type Controller = ReturnType<typeof useController>;

/** What a new Session runs with. */
function Options({ api, app }: { api: Api; app: Controller }) {
  const { t, chosenRecipe, sessionModelContract, worktree, folders } = app;
  const inFolder = folders.some((folder) => folder.Id === app.workspace);
  return (
    <div className="create-form">
      {chosenRecipe && chosenRecipe.SelectableModels.length > 0 && (
        <label>
          {t('conversationModel')}
          <Select value={app.sessionModel} onChange={(event) => app.setSessionModel(event.target.value)}>
            <option value="">{t('sessionModelDefault')}</option>
            {chosenRecipe.SelectableModels.map((id) => (
              <option key={id}>{id}</option>
            ))}
          </Select>
        </label>
      )}
      {sessionModelContract && (
        <Controls
          t={t}
          controls={sessionModelContract.Controls}
          fields={app.controlFields}
          setFields={app.setControlFields}
          pinned={chosenRecipe?.PinnedControls}
        />
      )}
      {app.workspaces.length + folders.length > 1 && (
        <label>
          {t('workspace')}
          <Select value={app.workspace} onChange={(event) => app.setWorkspace(event.target.value)}>
            {app.workspaces.map((id) => (
              <option key={id}>{id}</option>
            ))}
            {folders.map((folder) => (
              <option key={folder.Id} value={folder.Id}>
                {folderName(folder)}
              </option>
            ))}
          </Select>
        </label>
      )}
      {!inFolder && (
        <label className="checkbox">
          <input
            type="checkbox"
            checked={worktree !== null}
            onChange={(event) => app.setWorktree(event.target.checked ? '' : null)}
          />
          {t('worktreeNew')}
        </label>
      )}
      {!inFolder && worktree !== null && (
        <label>
          {t('worktreeNameOptional')}
          <input value={worktree} onChange={(event) => app.setWorktree(event.target.value)} />
        </label>
      )}
      {supports(api, 'AnonymousSessions') && (
        <label className="checkbox" title={t('anonymousSessionHint')}>
          <input type="checkbox" checked={app.anonymous} onChange={(event) => app.setAnonymous(event.target.checked)} />
          {t('anonymousSessionOption')}
        </label>
      )}
      {supports(api, 'ApprovalModes') && api.holds('Approvals:Auto') && (
        <label>
          {t('approvalModes')}
          <Select
            value={app.approvalMode}
            onChange={(event) => app.setApprovalMode(event.target.value as ApprovalMode)}
          >
            <option value="Ask">{t('approvalModeAsk')}</option>
            <option value="Auto">{t('approvalModeAuto')}</option>
            <option value="ApproveAll">{t('approvalModeApproveAll')}</option>
          </Select>
        </label>
      )}
    </div>
  );
}

/** Writing the first message creates the Session that answers it. */
export function NewSession({ api, app }: { api: Api; app: Controller }) {
  const { t } = app;
  const [text, setText] = useState('');
  const [files, setFiles] = useState<{ file: File; preview?: string }[]>([]);
  const attaching = useAttaching(true, (added) =>
    setFiles((previous) => [
      ...previous,
      ...added.map((file) => ({
        file,
        preview: file.type.startsWith('image/') ? URL.createObjectURL(file) : undefined,
      })),
    ]),
  );
  if (!api.holds('Sessions:Write')) return null;
  const ready = !app.busy && !!app.recipe && !!app.workspace && !!text.trim();
  const folder = app.folders.find((folder) => folder.Id === app.workspace);
  const marks = [
    ...(folder ? [folderName(folder)] : app.workspaces.length + app.folders.length > 1 ? [app.workspace] : []),
    ...(folder || app.worktree === null ? [] : [t('worktreeNew')]),
    ...(app.anonymous ? [t('anonymousSession')] : []),
    ...(app.approvalMode === 'Ask' ? [] : [t(approvalModeName[app.approvalMode])]),
  ];
  return (
    <>
      <form
        className={attaching.dragging ? 'composer new-session dragging' : 'composer new-session'}
        {...attaching.dropping}
        onSubmit={(event) => {
          event.preventDefault();
          if (ready)
            void app.begin(
              text,
              files.map(({ file }) => file),
            );
        }}
      >
        <AttachedFiles
          t={t}
          files={files.map(({ file, preview }, index) => ({
            id: String(index),
            name: file.name,
            mediaType: file.type,
            preview,
          }))}
          remove={(id) => setFiles(files.filter((_, index) => String(index) !== id))}
        />
        <textarea
          onPaste={attaching.onPaste}
          autoFocus
          aria-label={t('message')}
          placeholder={t('message')}
          rows={2}
          value={text}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            if (!sends(event)) return;
            event.preventDefault();
            if (ready) event.currentTarget.form?.requestSubmit();
          }}
        />
        <div className="composer-row">
          <FilePicker picker={attaching.picker} picked={attaching.picked} />
          <button
            type="button"
            className="icon-button"
            aria-label={t('attachFile')}
            title={t('attachFile')}
            onClick={attaching.pick}
          >
            <Icon name="plus" />
          </button>
          <RecipePicker
            api={api}
            catalog={app.catalog}
            chosen={app.recipe}
            choose={app.setRecipe}
            label={t('recipe')}
          />
          {marks.length ? (
            <Menu panel label={t('options')} content={<Options api={api} app={app} />}>
              <span>{marks.join(' · ')}</span>
            </Menu>
          ) : (
            <Menu panel icon="tune" label={t('options')} content={<Options api={api} app={app} />} />
          )}
          <button className="icon-button primary" disabled={!ready} aria-label={t('send')} title={t('send')}>
            <Icon name="send" />
          </button>
        </div>
      </form>
    </>
  );
}
