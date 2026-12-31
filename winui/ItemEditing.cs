using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private readonly DispatcherTimer autosave = new() { Interval = TimeSpan.FromMilliseconds(700) };
    private Func<object>? readDetails;
    private Action? UpdateDetails;
    private long editGroup;
    private TextBlock? saveStatus;
    private StackPanel? branchMoves;
    private CheckBox? makeTask;

    private void WireAutosave()
    {
        autosave.Tick += async (_, _) =>
        {
            if (busy || opening || exporting || hostDialog || hostCheckingClose || dragPointer != null) return;
            autosave.Stop();
            await GuardAsync(SaveDetails);
        };
        search.TextChanged += (_, _) =>
        {
            if (branchMoves != null && page == 0) branchMoves.Visibility = ShowIf(search.Text.Trim().Length == 0);
        };
    }

    private void EndDetails()
    {
        autosave.Stop();
        readDetails = null;
        UpdateDetails = null;
        pending = null;
        saveStatus = null;
        branchMoves = null;
        makeTask = null;
        editTitle = null;
        createItem = null;
        addPlace = null;
    }

    private void BindDetails(uint id, TextBox title, ComboBox stage, TextBox owner, TextBox blocker, TextBox notes, TextBlock status)
    {
        saveStatus = status;
        status.Text = "Details save locally after typing.";
        Control? lastField = null;
        pending = () =>
        {
            var item = Lookup(id).Item;
            return title.Text != item.Title || stage.SelectedIndex < 0 || Stages[stage.SelectedIndex] != item.Stage ||
                owner.Text != item.Owner || blocker.Text != item.Blocker || notes.Text.ReplaceLineEndings() != item.Notes.ReplaceLineEndings();
        };
        readDetails = () => new
        {
            op = "edit", id, title = title.Text, owner = owner.Text, blocker = blocker.Text,
            notes = notes.Text.ReplaceLineEndings("\n"), group = editGroup,
            stage = stage.SelectedIndex < 0 ? throw new InvalidOperationException("Choose a status.") : Stages[stage.SelectedIndex]
        };
        void Change(Control field)
        {
            if (title != editTitle) return;
            if (lastField != field || field == stage) editGroup++;
            lastField = field;
            autosave.Stop();
            if (pending?.Invoke() == true)
            {
                status.Text = "Edited • Waiting to save…";
                autosave.Start();
            }
            else status.Text = "Saved locally";
            ShowProgress();
        }
        foreach (var box in new[] { title, owner, blocker, notes })
            box.TextChanged += (_, _) => Change(box);
        void EnableBlocker() => blocker.IsEnabled = stage.SelectedIndex != 3 || blocker.Text.Length != 0;
        EnableBlocker();
        stage.SelectionChanged += (_, _) => { EnableBlocker(); Change(stage); };
    }

    // The inspector stays mounted while Rust validates and durably saves the
    // snapshot. Text typed during that round trip is a new pending revision.
    private async Task SaveDetails()
    {
        if (busy || opening || exporting || readDetails == null || saveStatus == null || pending?.Invoke() != true) return;
        autosave.Stop();
        var status = saveStatus;
        status.Text = "Saving locally…";
        try
        {
            await Edit(readDetails(), fromFields: true, keepInspector: true);
            if (pending?.Invoke() == true)
            {
                status.Text = "Edited • Waiting to save…";
                autosave.Start();
            }
            else status.Text = "Saved locally";
        }
        catch (Exception error) when (error is PreviewException or InvalidOperationException)
        {
            status.Text = "Not saved • Correct the fields, retry, or save an editable copy.";
            throw;
        }
    }

    private DropDownButton ProjectMenu()
    {
        var menu = new MenuFlyout();
        void Add(string title, string shortcut, Func<Task> run)
        {
            var option = new MenuFlyoutItem { Text = title, KeyboardAcceleratorTextOverride = shortcut };
            option.Click += async (_, _) => await GuardAsync(run);
            menu.Items.Add(option);
        }
        Add("New project…", "Ctrl+N", () => NameProject(true));
        Add("Open copy…", "Ctrl+O", Open);
        Add("Rename project…", "", () => NameProject(false));
        menu.Items.Add(new MenuFlyoutSeparator());
        Add("Save locally / retry", "Ctrl+S", SaveLocal);
        Add("Save editable copy…", "Ctrl+Shift+S", SaveCopy);
        Add("Exports", "Ctrl+E", () => { GoTo(3); return Task.CompletedTask; });
        Add("Quick guide", "F1", QuickGuide);
        return new DropDownButton { Content = "Project", Flyout = menu };
    }

    private DropDownButton AddMenu(int workspace)
    {
        var menu = new MenuFlyout();
        void Add(string title, int placement, bool task)
        {
            var option = new MenuFlyoutItem { Text = title };
            option.Click += (_, _) => FocusAdd(placement, task);
            menu.Items.Add(option);
        }
        bool tasksOnly = workspace == 2;
        if (!tasksOnly) Add("Top-level idea", 0, false);
        Add("Top-level task", 0, true);
        Add(tasksOnly ? "Child task" : "Child idea", 1, tasksOnly);
        Add(tasksOnly ? "Sibling task" : "Sibling idea", 2, tasksOnly);
        return new DropDownButton { Content = "＋ Add", Flyout = menu };
    }

    private void FocusAdd(int placement, bool task)
    {
        if (busy || page > 2 || makeTask == null || addPlace == null || adding == null) return;
        if (placement >= addPlace.Items.Count) { Notify("Select a branch first."); return; }
        SetInspector(page, true);
        addPlace.SelectedIndex = placement;
        makeTask.IsChecked = task;
        adding.PlaceholderText = task ? "New task" : "New idea";
        adding.Focus(FocusState.Keyboard);
    }

    private async Task NameProject(bool create)
    {
        if (book == null || hostDialog || busy || opening || exporting) return;
        if (pending?.Invoke() == true) await SaveDetails();
        if (adding?.Text.Length > 0 || pending?.Invoke() == true)
            throw new InvalidOperationException("Finish the current item first.");
        var field = Field("Project name");
        field.MaxLength = 240;
        field.Text = page == 3 && Unapplied ? name.Text : create ? "" : book.Name;
        var body = new StackPanel { Spacing = 10, Children = { field } };
        if (create) body.Children.Add(new TextBlock
        {
            TextWrapping = TextWrapping.Wrap,
            Text = "This replaces the active project after saving its work to a local Previous-*.outline backup."
        });
        var dialog = new ContentDialog
        {
            XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme, Content = body,
            Title = create ? "New project" : "Rename project", CloseButtonText = "Cancel",
            PrimaryButtonText = create ? "Back up and create" : "Rename",
            DefaultButton = ContentDialogButton.Primary, IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(field.Text)
        };
        field.TextChanged += (_, _) => dialog.IsPrimaryButtonEnabled = !string.IsNullOrWhiteSpace(field.Text);
        dialog.Opened += (_, _) => { field.Focus(FocusState.Keyboard); field.SelectAll(); };
        hostDialog = true;
        try { if (await dialog.ShowAsync() != ContentDialogResult.Primary) return; }
        finally { hostDialog = false; }
        await Edit(new { op = create ? "new" : "rename", name = field.Text.Trim(), confirmed = true }, fromFields: true);
        if (create) NewWorkspace();
    }

    private async Task SaveCopy()
    {
        if (book == null || busy || opening || exporting || hostDialog) return;
        if ((page == 3 && Unapplied) || adding?.Text.Length > 0)
            throw new InvalidOperationException("Apply or reset the project name or new item before saving a copy.");
        var draft = pending?.Invoke() == true ? readDetails?.Invoke() : null;
        var field = Field("New filename without extension");
        field.Text = book.Filename;
        var dialog = new ContentDialog
        {
            XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme,
            Title = "Save an editable .outline copy", PrimaryButtonText = "Choose folder", CloseButtonText = "Cancel",
            DefaultButton = ContentDialogButton.Primary,
            Content = new StackPanel
            {
                Spacing = 10,
                Children =
                {
                    field, new TextBlock
                    {
                        TextWrapping = TextWrapping.Wrap,
                        Text = (draft == null ? "" : "This includes the current item draft without changing the active project. ") +
                            "Use an unused filename. Existing copies are never replaced."
                    }
                }
            }
        };
        hostDialog = true;
        try { if (await dialog.ShowAsync() != ContentDialogResult.Primary) return; }
        finally { hostDialog = false; }
        await WriteExport("copy", field.Text.Trim(), draft);
    }
}
