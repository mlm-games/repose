package rust.repose;

import android.app.Activity;
import android.content.Context;
import android.os.Build;
import android.text.Editable;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

public final class ReposeEditor extends View {
    private final InputMethodManager manager;
    private long session;
    private long revision;
    private int inputType;
    private int options;
    private String text;
    private int start;
    private int end;
    private int composingStart;
    private int composingEnd;
    private Connection connection;

    private ReposeEditor(Activity activity) {
        super(activity);
        manager = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
        setFocusableInTouchMode(true);
        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_NO);
        setSaveEnabled(false);
        setWillNotDraw(true);
        if (Build.VERSION.SDK_INT >= 26) setImportantForAutofill(IMPORTANT_FOR_AUTOFILL_NO);
    }

    private static native void nativeEdit(long session, long revision, String text,
            int start, int end, int composingStart, int composingEnd);
    private static native void nativeAction(long session, int action);

    public static void sync(Activity activity, long session, long revision, String text,
            int start, int end, int composingStart, int composingEnd,
            int inputType, int options, int visibility) {
        activity.runOnUiThread(() -> {
            if (activity.isDestroyed()) return;
            ViewGroup root = activity.findViewById(android.R.id.content);
            if (root == null) return;
            ReposeEditor editor = null;
            for (int i = 0; i < root.getChildCount(); i++) {
                if (root.getChildAt(i) instanceof ReposeEditor) {
                    editor = (ReposeEditor) root.getChildAt(i);
                    break;
                }
            }
            if (session == 0) {
                if (editor != null) {
                    editor.manager.hideSoftInputFromWindow(editor.getWindowToken(), 0);
                    editor.connection = null;
                    editor.text = "";
                    editor.session = 0;
                    root.removeView(editor);
                }
                return;
            }
            if (editor == null) {
                editor = new ReposeEditor(activity);
                root.addView(editor, 1, 1);
            }
            editor.update(session, revision, text, start, end, composingStart, composingEnd,
                    inputType, options, visibility);
        });
    }

    private void update(long id, long ack, String value, int from, int to, int left, int right,
            int type, int imeOptions, int visibility) {
        boolean changed = id != session;
        if (changed || ack >= revision) {
            boolean restart = changed || type != inputType || imeOptions != options
                    || !value.equals(text);
            session = id;
            revision = ack;
            inputType = type;
            options = imeOptions;
            text = value;
            start = from;
            end = to;
            composingStart = left;
            composingEnd = right;
            if (restart) {
                connection = null;
                requestFocus();
                manager.restartInput(this);
            } else if (connection != null) {
                connection.synchronize();
                connection.notifySelection();
            }
        }
        if (visibility > 0) {
            requestFocus();
            post(() -> {
                if (session == id && isAttachedToWindow() && hasFocus()) {
                    manager.showSoftInput(this, 0);
                }
            });
        } else if (visibility < 0) {
            manager.hideSoftInputFromWindow(getWindowToken(), 0);
        }
    }

    @Override public boolean onCheckIsTextEditor() {
        return session != 0;
    }

    @Override public InputConnection onCreateInputConnection(EditorInfo out) {
        if (session == 0) return null;
        out.inputType = inputType;
        out.imeOptions = options;
        out.initialSelStart = start;
        out.initialSelEnd = end;
        if (Build.VERSION.SDK_INT >= 30) out.setInitialSurroundingText(text);
        connection = new Connection();
        connection.synchronize();
        return connection;
    }

    private final class Connection extends BaseInputConnection {
        private final Editable buffer = new SpannableStringBuilder(text);
        private int depth;
        private boolean synchronizing;
        private int monitor = -1;

        Connection() {
            super(ReposeEditor.this, true);
        }

        void synchronize() {
            synchronizing = true;
            Selection.setSelection(buffer, start, end);
            if (composingStart >= 0 && composingEnd > composingStart) {
                super.setComposingRegion(composingStart, composingEnd);
            } else {
                removeComposingSpans(buffer);
            }
            synchronizing = false;
        }

        @Override public Editable getEditable() {
            return connection == this ? buffer : null;
        }

        @Override public boolean beginBatchEdit() {
            if (connection != this) return false;
            depth++;
            return true;
        }

        @Override public boolean endBatchEdit() {
            if (depth > 0) depth--;
            if (depth == 0) publish();
            return depth > 0;
        }

        @Override public boolean setSelection(int from, int to) {
            boolean ok = super.setSelection(from, to);
            if (depth == 0) publish();
            return ok;
        }

        private void publish() {
            if (synchronizing || connection != this) return;
            String value = buffer.toString();
            int from = Selection.getSelectionStart(buffer);
            int to = Selection.getSelectionEnd(buffer);
            int left = getComposingSpanStart(buffer);
            int right = getComposingSpanEnd(buffer);
            if (from < 0 || to < 0 || (value.equals(text) && from == start && to == end
                    && left == composingStart && right == composingEnd)) return;
            start = from;
            end = to;
            composingStart = left;
            composingEnd = right;
            text = value;
            nativeEdit(session, ++revision, text, start, end, composingStart, composingEnd);
            notifySelection();
        }

        void notifySelection() {
            if (monitor >= 0) manager.updateExtractedText(ReposeEditor.this, monitor, extracted());
            manager.updateSelection(ReposeEditor.this, Math.min(start, end), Math.max(start, end),
                    composingStart, composingEnd);
        }

        private ExtractedText extracted() {
            ExtractedText result = new ExtractedText();
            result.text = buffer.toString();
            result.partialStartOffset = -1;
            result.selectionStart = Selection.getSelectionStart(buffer);
            result.selectionEnd = Selection.getSelectionEnd(buffer);
            return result;
        }

        @Override public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
            if (connection != this) return null;
            if ((flags & GET_EXTRACTED_TEXT_MONITOR) != 0 && request != null) {
                monitor = request.token;
            }
            return extracted();
        }

        @Override public boolean performEditorAction(int action) {
            if (connection != this) return false;
            publish();
            nativeAction(session, action);
            return true;
        }

        @Override public boolean sendKeyEvent(KeyEvent event) {
            if (connection != this) return false;
            publish();
            super.sendKeyEvent(event);
            return true;
        }

        @Override public void closeConnection() {
            if (connection == this) {
                depth = 0;
                super.closeConnection();
                connection = null;
            }
        }
    }
}
