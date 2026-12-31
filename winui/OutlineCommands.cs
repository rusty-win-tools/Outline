using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.System;
using Windows.UI.Core;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private readonly List<(Border Card, ColumnDefinition Column, ToggleButton Toggle)> inspectors = [];
    private readonly CheckBox allLinks = new() { Content = "All links", IsChecked = true };
    private TextBox? editTitle;
    private ComboBox? addPlace;
    private Func<Task>? createItem;
    private uint? moving;
    private bool opening;

    private void WireOutline()
    {
        Root.PreviewKeyDown += OutlineKeys;
        Root.AllowDrop = true;
        Root.DragOver += (_, e) =>
        {
            if (e.DataView.Contains(StandardDataFormats.StorageItems)) e.AcceptedOperation = DataPackageOperation.Copy;
        };
        Root.Drop += async (_, e) =>
        {
            if (!e.DataView.Contains(StandardDataFormats.StorageItems)) return;
            var deferral = e.GetDeferral();
            try
            {
                await GuardAsync(async () =>
                {
                    var items = await e.DataView.GetStorageItemsAsync();
                    if (items.Count != 1 || items[0] is not StorageFile file)
                        throw new InvalidOperationException("Drop one .outline project.");
                    await ReviewOutline([file.Path]);
                });
            }
            finally { deferral.Complete(); }
        };
        ideas.CanDragItems = true;
        ideas.DragItemsStarting += (_, e) =>
        {
            if (busy || Unapplied || search.Text.Trim().Length != 0 || e.Items.Count != 1 ||
                e.Items[0] is not ListViewItem { Tag: uint id })
            {
                e.Cancel = true;
                return;
            }
            moving = id;
            e.Data.SetData("RustyOutline.Branch", id.ToString());
            e.Data.RequestedOperation = DataPackageOperation.Move;
        };
        ideas.DragItemsCompleted += (_, _) => moving = null;
        AddAccelerator(VirtualKey.O, VirtualKeyModifiers.Control, async () => await GuardAsync(Open));
        AddAccelerator(VirtualKey.S, VirtualKeyModifiers.Control, async () => await GuardAsync(SaveLocal));
        AddAccelerator(VirtualKey.E, VirtualKeyModifiers.Control, () => GoTo(3));
        AddAccelerator(VirtualKey.S, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, async () => await GuardAsync(SaveCopy));
        AddAccelerator(VirtualKey.N, VirtualKeyModifiers.Control, async () => await GuardAsync(() => NameProject(true)));
        AddAccelerator(VirtualKey.F1, VirtualKeyModifiers.None, async () => await GuardAsync(QuickGuide));
    }

    private async Task ReviewOutline(string[] paths)
    {
        if (paths.Length != 1 || !LocalInputPaths(paths) || !paths[0].EndsWith(".outline", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Open one .outline project at a time.");
        if (busy || opening || exporting || Unapplied || dragPointer != null)
            throw new InvalidOperationException("Finish your edits or reset the fields before opening another project.");
        opening = true;
        try
        {
            var result = await CallAsync(new { op = "prepare", paths });
            if (Unapplied)
            {
                await CallAsync(new { op = "cancel" });
                throw new InvalidOperationException("Finish the current edit before switching projects.");
            }
            if (!await ConfirmAsync($"Open a copy of “{result.GetProperty("name")}”?",
                $"{result.GetProperty("items")} items • {result.GetProperty("tasks")} tasks • {result.GetProperty("blocked")} blocked.\n" +
                "The active project will be backed up locally. The source file is never edited.", "Back up and open"))
            {
                await CallAsync(new { op = "cancel" });
                return;
            }
            opening = false;
            await Edit(new { op = "open", confirmed = true });
        }
        finally { opening = false; }
        NewWorkspace();
    }

    private Task RenameProject() => Edit(new { op = "rename", name = name.Text.Trim() }, true);

    private async Task SaveLocal()
    {
        if (busy || book == null || opening || exporting) return;
        if (page == 3 && Unapplied) await RenameProject();
        else if (adding?.Text.Length > 0) throw new InvalidOperationException("Choose Add or reset the new item before saving.");
        else if (pending?.Invoke() == true) await SaveDetails();
        else await Edit(new { op = "save" });
        if (!Unapplied) Notify("Project saved locally.", InfoBarSeverity.Success);
    }

    private void SetInspector(int index, bool visible)
    {
        var inspector = inspectors[index];
        inspector.Card.Visibility = ShowIf(visible);
        inspector.Column.Width = new(visible ? 278 : 0);
        inspector.Toggle.IsChecked = visible;
    }

    private void EnableRow(ListViewItem entry, uint id, bool queue)
    {
        entry.DoubleTapped += async (_, e) =>
        {
            e.Handled = true;
            if (busy || adding?.Text.Length > 0) return;
            await GuardAsync(async () =>
            {
                if (queue) await Visit(id);
                else { await Pick(id); FocusTitle(); }
            });
        };
        if (queue) return;
        entry.AllowDrop = true;
        entry.DragOver += (_, e) =>
        {
            if (moving is not uint from || from == id || !e.DataView.Contains("RustyOutline.Branch")) return;
            e.AcceptedOperation = DataPackageOperation.Move;
            e.DragUIOverride.Caption = $"Move branch under #{id}";
            e.Handled = true;
        };
        entry.Drop += async (_, e) =>
        {
            if (moving is not uint from || from == id || !e.DataView.Contains("RustyOutline.Branch")) return;
            moving = null;
            e.Handled = true;
            var deferral = e.GetDeferral();
            try { await GuardAsync(() => Edit(new { op = "move", direction = "under", id = from, target = id })); }
            finally { deferral.Complete(); }
        };
    }

    private Button VisitButton(Branch target)
    {
        var button = ActionButton($"#{target.Item.Id}  {target.Item.Title}", () => Visit(target.Item.Id, page == 1 ? 1 : 0));
        ToolTipService.SetToolTip(button, $"{target.Item.Title} • {target.Description}");
        button.HorizontalAlignment = HorizontalAlignment.Stretch;
        button.HorizontalContentAlignment = HorizontalAlignment.Left;
        return button;
    }

    private async Task Visit(uint id, int destination = 0)
    {
        link.IsChecked = false;
        await Edit(new { op = "select", id });
        search.Text = "";
        if (page != destination) GoTo(destination);
        if (destination == 1) CenterSelection();
        FocusWorkspace();
    }

    private async Task DeleteBranch(Branch branch)
    {
        if (await ConfirmAsync($"Delete “{branch.Item.Title}”?",
            $"This removes {branch.Count} item(s), including folded descendants.", "Delete"))
            await Edit(new { op = "delete", id = branch.Item.Id, confirmed = true });
    }

    private async Task PickTarget(Branch branch, bool dependency)
    {
        if (book == null || hostDialog || busy) return;
        if (pending?.Invoke() == true) await SaveDetails();
        if (Unapplied) throw new InvalidOperationException("Apply or reset the current details first.");
        var id = branch.Item.Id;
        var find = Field("Search title, owner or #ID");
        var list = new ListView { Height = 260 };
        var dialog = new ContentDialog
        {
            Title = dependency ? $"Add a prerequisite to #{id}" : $"Move branch #{id} under…",
            XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme,
            PrimaryButtonText = dependency ? "Link" : "Move", CloseButtonText = "Cancel",
            IsPrimaryButtonEnabled = false, Content = new StackPanel { Spacing = 10, Children = { find, list } }
        };
        var children = book.Rows.SkipWhile(r => r.Item.Id != id).Take(branch.Count).Select(r => r.Item.Id).ToHashSet();
        var choices = book.Rows.Where(r => dependency ? r.Item.Id != id && !branch.Item.Needs.Contains(r.Item.Id) :
            !children.Contains(r.Item.Id)).ToArray();
        list.SelectionChanged += (_, _) => dialog.IsPrimaryButtonEnabled = list.SelectedItem != null;
        void Filter()
        {
            list.Items.Clear();
            if (!dependency) list.Items.Add(new ListViewItem { Content = "Top level" });
            string query = find.Text.Trim();
            foreach (var choice in choices)
            {
                var caption = $"#{choice.Item.Id}  {choice.Item.Title}  {choice.Item.Owner}";
                if (caption.Contains(query, StringComparison.OrdinalIgnoreCase))
                    list.Items.Add(new ListViewItem { Content = caption, Tag = choice.Item.Id });
            }
            if (list.Items.Count == 0)
                list.Items.Add(new ListViewItem { IsEnabled = false, Content = "No matching targets." });
        }
        find.TextChanged += (_, _) => Filter();
        Filter();
        hostDialog = true;
        try { if (await dialog.ShowAsync() != ContentDialogResult.Primary) return; }
        finally { hostDialog = false; }
        if (list.SelectedItem is not ListViewItem selected) return;
        uint? target = selected.Tag as uint?;
        if (dependency && target != null) await Edit(new { op = "link", id, target });
        else if (!dependency) await Edit(new { op = "move", direction = "under", id, target });
    }

    private void CenterSelection()
    {
        if (book == null || SelectedBranch?.Position is not double[] p) return;
        map.Center(new(p[0] + book.CardWidth / 2, p[1] + book.CardHeight / 2));
    }

    private void FocusWorkspace()
    {
        if (page == 3) return;
        Control surface = page switch { 1 => map.Surface, 2 => tasks, _ => ideas };
        surface.Focus(FocusState.Keyboard);
    }

    private void FocusTitle()
    {
        if (editTitle == null || page == 3) return;
        SetInspector(page, true);
        editTitle.Focus(FocusState.Keyboard);
        editTitle.SelectAll();
    }

    private async Task NavigateRows(VirtualKey key, uint[] visible, Branch? row)
    {
        if (visible.Length == 0 || book == null) return;
        if (key is VirtualKey.Left or VirtualKey.Right)
        {
            if (row == null || page == 2 || (page == 0 && search.Text.Trim().Length > 0)) return;
            bool right = key == VirtualKey.Right;
            if (row.Count > 1 && right == row.Folded) await Edit(new { op = "fold", id = row.Item.Id });
            else if (!right && row.Item.Parent is uint parent) await Pick(parent);
            else if (right && book.Rows.FirstOrDefault(r => r.Item.Parent == row.Item.Id) is Branch child) await Pick(child.Item.Id);
        }
        else
        {
            int index = row == null ? -1 : Array.IndexOf(visible, row.Item.Id);
            int target = key switch
            {
                VirtualKey.Home => 0, VirtualKey.End => visible.Length - 1,
                VirtualKey.Up => index < 0 ? visible.Length - 1 : Math.Max(0, index - 1),
                _ => Math.Min(index + 1, visible.Length - 1)
            };
            await Pick(visible[target]);
        }
        if (page == 1 && !map.Fitting) CenterSelection();
    }

    private static bool Held(VirtualKey key) =>
        (InputKeyboardSource.GetKeyStateForCurrentThread(key) & CoreVirtualKeyStates.Down) != 0;

    private async void OutlineKeys(object sender, KeyRoutedEventArgs e)
    {
        if (hostDialog || hostClosing || hostCheckingClose || busy || opening || exporting || page > 2 ||
            book == null || Held(VirtualKey.Menu) || Held(VirtualKey.Shift)) return;
        var focus = FocusManager.GetFocusedElement(Root.XamlRoot);
        bool ctrl = Held(VirtualKey.Control);
        if (e.Key == VirtualKey.F && ctrl && page != 1)
        {
            var box = page == 2 ? findTasks : search;
            box.Focus(FocusState.Keyboard);
            box.SelectAll();
            e.Handled = true;
            return;
        }
        if (e.Key == VirtualKey.Escape)
        {
            if (focus is ComboBox { IsDropDownOpen: true }) return;
            e.Handled = true;
            if (dragPointer != null)
            {
                StopDrag();
                map.Viewport.ReleasePointerCaptures();
            }
            if (ReferenceEquals(focus, search)) search.Text = "";
            if (ReferenceEquals(focus, findTasks)) findTasks.Text = "";
            if (adding != null && ReferenceEquals(focus, adding)) adding.Text = "";
            link.IsChecked = false;
            MapHint();
            if (pending?.Invoke() == true) await GuardAsync(SaveDetails);
            FocusWorkspace();
            return;
        }
        if (focus is TextBox field)
        {
            if (e.Key != VirtualKey.Enter || field == search || field == findTasks || (field.AcceptsReturn && !ctrl)) return;
            Func<Task>? commit = field == adding ? createItem : SaveDetails;
            if (commit == null) return;
            e.Handled = true;
            await GuardAsync(commit);
            if (!Unapplied) FocusWorkspace();
            return;
        }
        if (focus is ComboBox or ButtonBase or NavigationViewItem || Unapplied || dragPointer != null) return;
        uint[] visible = page == 1 ? book.Rows.Where(r => r.Position != null).Select(r => r.Item.Id).ToArray() :
            (page == 0 ? ideas : tasks).Items.OfType<ListViewItem>().Select(i => i.Tag).OfType<uint>().ToArray();
        Branch? row = selection is uint pick && visible.Contains(pick) ? SelectedBranch : null;
        if (e.Key == VirtualKey.Enter || (!ctrl && e.Key == VirtualKey.Insert))
        {
            FocusAdd(row == null || ctrl ? 0 : e.Key == VirtualKey.Insert ? 1 : 2, page == 2);
            e.Handled = true;
            return;
        }
        if (!ctrl && e.Key == VirtualKey.F2 && row != null) { FocusTitle(); e.Handled = true; return; }
        if (page == 1 && ctrl && e.Key == VirtualKey.Number0) { map.Fit(); e.Handled = true; return; }
        if (page == 1 && !ctrl && e.Key == VirtualKey.F6) { CenterSelection(); e.Handled = true; return; }
        Func<Task>? action = (ctrl, e.Key) switch
        {
            (true, VirtualKey.Z) => () => Edit(new { op = "undo" }),
            (true, VirtualKey.Y) => () => Edit(new { op = "redo" }),
            (true, VirtualKey.M or VirtualKey.L) when row != null => () => PickTarget(row, e.Key == VirtualKey.L),
            (false, VirtualKey.Delete) when row != null => () => DeleteBranch(row),
            (false, VirtualKey.Space) when row != null => () => Edit(new { op = "toggle", id = row.Item.Id }),
            (false, VirtualKey.Home or VirtualKey.End or VirtualKey.Left or VirtualKey.Up or VirtualKey.Right or VirtualKey.Down) =>
                () => NavigateRows(e.Key, visible, row),
            (true, VirtualKey.Left or VirtualKey.Up or VirtualKey.Right or VirtualKey.Down)
                when row != null && page != 2 && (page != 0 || search.Text.Trim().Length == 0) =>
                () => Edit(new
                {
                    op = "move", id = row.Item.Id,
                    direction = e.Key switch { VirtualKey.Left => "outdent", VirtualKey.Right => "indent", VirtualKey.Up => "up", _ => "down" }
                }),
            _ => null
        };
        if (action != null)
        {
            e.Handled = true;
            await GuardAsync(action);
        }
    }

    private async Task QuickGuide()
    {
        var guide = new ContentDialog
        {
            XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme, Title = "Working in Outline", CloseButtonText = "Close",
            Content = new TextBlock
            {
                TextWrapping = TextWrapping.Wrap,
                Text = "Add an idea, then Insert for a child, Enter for a sibling or Ctrl+Enter for a root. Use F2 to rename. Enter applies a field; use Ctrl+Enter for notes. Escape leaves a field.\n\n" +
                    "Use the arrows to navigate, Ctrl+arrows to reorganize, Ctrl+M to move and Ctrl+L to add a prerequisite. Space makes a task, completes or reopens it. Unfinished prerequisites and external blockers prevent completion.\n\n" +
                    "Ctrl+F finds items, including inside folded branches. Ctrl+0 fits the map; F6 centers the selection. Ctrl+Z / Ctrl+Y undo or redo an edit.\n\n" +
                    "Details autosave after typing. Ctrl+S retries a save. Ctrl+Shift+S saves an editable copy, including pending details. Ctrl+E opens exports."
            }
        };
        hostDialog = true;
        try { await guide.ShowAsync(); }
        finally { hostDialog = false; }
    }

    private void PreviewMarkdown(string text, string size)
    {
        var pages = new List<string>();
        for (int start = 0; start < text.Length;)
        {
            int end = Math.Min(start + 12000, text.Length);
            if (end != text.Length)
            {
                int newline = text.LastIndexOf('\n', end - 1, end - start);
                if (newline >= start) end = newline + 1;
                else if (char.IsHighSurrogate(text[end - 1])) end--;
            }
            pages.Add(text[start..end]);
            start = end;
        }
        if (pages.Count == 0) pages.Add("No entries.");
        int index = 0;
        var body = new TextBlock
        {
            TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true,
            FontFamily = new Microsoft.UI.Xaml.Media.FontFamily("Cascadia Mono, Consolas")
        };
        var scroll = new ScrollViewer { Content = body };
        var copy = ActionButton("Copy Markdown", () =>
        {
            var package = new DataPackage();
            package.SetText(text);
            Clipboard.SetContent(package);
            Notify("Markdown copied.", InfoBarSeverity.Success);
            return Task.CompletedTask;
        });
        var previous = IconButton("\uE76B", "Previous section");
        var next = IconButton("\uE76C", "Next section");
        var count = Caption("");
        void Display()
        {
            body.Text = pages[index];
            count.Text = $"{index + 1} / {pages.Count}";
            previous.IsEnabled = index > 0;
            next.IsEnabled = index + 1 < pages.Count;
            if (scroll.IsLoaded) scroll.ChangeView(null, 0, null, true);
        }
        previous.Click += (_, _) => { if (index > 0) { index--; Display(); } };
        next.Click += (_, _) => { if (index + 1 < pages.Count) { index++; Display(); } };
        Display();
        var header = new StackPanel { Spacing = 5, Children = { Strip(copy, Caption(size)) } };
        if (pages.Count > 1) header.Children.Add(Strip(previous, count, next));
        preview.Content = Above(header, scroll);
    }
}
