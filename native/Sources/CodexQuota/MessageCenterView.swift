import AppKit
import QuotaCore

private final class MessageDetailDocument: NSView { override var isFlipped: Bool { true } }
private final class MessageTableView: NSTableView {
    var activateSelected: (() -> Void)?
    override func mouseDown(with event: NSEvent) {
        let clicked = row(at: convert(event.locationInWindow, from: nil))
        if clicked >= 0 && clicked == selectedRow { activateSelected?(); return }
        super.mouseDown(with: event)
    }
    override func keyDown(with event: NSEvent) {
        if event.keyCode == 36 || event.keyCode == 76 { activateSelected?(); return }
        super.keyDown(with: event)
    }
}

private final class MessageRowView: NSTableRowView {
    // Our selection is a subtle tint, not AppKit's solid accent fill. Keep
    // semantic label colors instead of the automatic white selected text.
    override var interiorBackgroundStyle: NSView.BackgroundStyle { .light }
    override func drawSelection(in dirtyRect: NSRect) {
        guard selectionHighlightStyle != .none else { return }
        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 4, dy: 3), xRadius: 10, yRadius: 10)
        NSColor.controlAccentColor.withAlphaComponent(0.10).setFill()
        path.fill()
        NSColor.controlAccentColor.setStroke()
        path.lineWidth = 1.5; path.stroke()
    }
}

@MainActor final class MessageCenterView: NSView, NSTableViewDataSource, NSTableViewDelegate {
    private let router: AppNotificationRouter
    private let copy: ExperienceCopy
    private let dates = DateFormatter()
    private let logo = QuotaThemeIconView(frame: .zero)
    private let brand = NSTextField(labelWithString: "QuotaBar")
    private let heading = NSTextField(labelWithString: "")
    private let unreadCount = NSTextField(labelWithString: "")
    private let allRead = SettingsAccentButton(frame: .zero)
    private let clearRead = SettingsAccentButton(frame: .zero)
    private let back = SettingsAccentButton(frame: .zero)
    private let errorLabel = NSTextField(wrappingLabelWithString: "")
    private let retry = SettingsAccentButton(frame: .zero)
    private let footer = NSTextField(wrappingLabelWithString: "")
    private let listScroll = NSScrollView()
    private let table = MessageTableView()
    private let empty = NSTextField(wrappingLabelWithString: "")
    private let detailScroll = NSScrollView()
    private let detail = MessageDetailDocument()
    private let divider = NSBox()
    private var detailParts: [NSView] = []
    private var renderedKey: MessageCenterKey?
    private var pendingDetailOrigin: NSPoint?
    private var rows: [MessageCenterRecord] = []
    private var observer: UUID?
    private var rendering = false
    private var showingDetail = false
    private(set) var selectedKey: MessageCenterKey?
    override var isFlipped: Bool { true }

    init(router: AppNotificationRouter, language: CodexDisplayLanguage) {
        self.router = router; copy = ExperienceCopy(language)
        super.init(frame: NSRect(x: 0, y: 0, width: 900, height: 600))
        autoresizingMask = [.width, .height]
        dates.locale = Locale(identifier: language == .english ? "en_US" : language == .simplifiedChinese ? "zh_CN" : "zh_TW")
        dates.dateStyle = .medium; dates.timeStyle = .short
        heading.stringValue = copy.text("Messages", "消息提醒", "消息提醒"); heading.font = .systemFont(ofSize: 20, weight: .semibold)
        heading.alignment = .center; brand.font = .systemFont(ofSize: 15, weight: .semibold)
        unreadCount.identifier = .init("messages.unreadCount"); unreadCount.font = .systemFont(ofSize: 12); unreadCount.textColor = .secondaryLabelColor
        configure(allRead, title: copy.text("Mark all read", "全部已读", "全部已讀"), id: "messages.allRead", action: #selector(allReadTapped))
        configure(clearRead, title: copy.text("Clear read", "清理已读", "清理已讀"), id: "messages.clearRead", action: #selector(clearReadTapped))
        configure(back, title: copy.text("Back to list", "返回列表", "返回列表"), id: "messages.back", action: #selector(backTapped))
        configure(retry, title: copy.text("Retry saving", "重试本地存储", "重試本機儲存"), id: "messages.retry", action: #selector(retryTapped))
        errorLabel.identifier = .init("messages.storageError"); errorLabel.font = .systemFont(ofSize: 11); errorLabel.textColor = .systemRed; errorLabel.isSelectable = true
        footer.identifier = .init("messages.localStatus"); footer.font = .systemFont(ofSize: 11); footer.textColor = .secondaryLabelColor
        let column = NSTableColumn(identifier: .init("message")); column.minWidth = 150; column.resizingMask = .autoresizingMask; table.addTableColumn(column)
        table.headerView = nil; table.rowHeight = 84; table.intercellSpacing = NSSize(width: 0, height: 4)
        table.dataSource = self; table.delegate = self; table.allowsEmptySelection = true; table.allowsMultipleSelection = false
        table.activateSelected = { [weak self] in self?.openSelectedMessage() }
        table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle; table.identifier = .init("messages.list")
        table.setAccessibilityLabel(copy.text("Messages", "消息列表", "消息列表"))
        listScroll.documentView = table; listScroll.hasVerticalScroller = true; listScroll.autohidesScrollers = true
        listScroll.identifier = .init("messages.listScroll"); listScroll.borderType = .lineBorder
        detailScroll.documentView = detail; detailScroll.hasVerticalScroller = true; detailScroll.autohidesScrollers = true
        detailScroll.identifier = .init("messages.detailScroll"); detailScroll.borderType = .lineBorder
        divider.boxType = .separator
        empty.font = .systemFont(ofSize: 13); empty.textColor = .secondaryLabelColor; empty.alignment = .center; empty.identifier = .init("messages.empty")
        for child in [logo, brand, heading, unreadCount, allRead, clearRead, back, errorLabel, retry, listScroll, empty, detailScroll, divider, footer] { addSubview(child) }
        observer = router.observeMessages { [weak self] in self?.refresh() }
        refresh(); refreshColors()
    }
    required init?(coder: NSCoder) { nil }
    deinit { if let observer { MainActor.assumeIsolated { router.removeMessageObserver(observer) } } }
    func detach() { if let observer { router.removeMessageObserver(observer); self.observer = nil } }
    private func configure(_ button: NSButton, title: String, id: String, action: Selector) {
        button.title = title; button.target = self; button.action = action; button.bezelStyle = .rounded; button.font = .systemFont(ofSize: 12, weight: .semibold)
        button.identifier = .init(id); button.setAccessibilityLabel(title)
        // SettingsAccentButton requires its natural width and 40pt height. Match
        // those before attaching to this manually framed window to avoid mask conflicts.
        button.setFrameSize(button.intrinsicContentSize)
    }
    func refresh() {
        guard !rendering else { return }; rendering = true; defer { rendering = false }
        rows = router.messageHistory
        unreadCount.stringValue = copy.text("Unread", "未读", "未讀") + " (\(router.messageUnreadCount))"
        table.reloadData()
        if let selectedKey, let index = rows.firstIndex(where: { $0.key == selectedKey }) {
            table.selectRowIndexes(IndexSet(integer: index), byExtendingSelection: false)
        } else {
            selectedKey = nil
            showingDetail = false
            table.deselectAll(nil)
        }
        allRead.isEnabled = router.messageUnreadCount > 0 && router.messageStorageError == nil
        clearRead.isEnabled = rows.contains { $0.readAtMilliseconds != nil } && router.messageStorageError == nil
        empty.stringValue = copy.text("No messages yet", "暂无消息", "目前沒有訊息")
        empty.isHidden = !rows.isEmpty
        let error = router.messageStorageError
        errorLabel.stringValue = error.map { copy.text("Local message storage is unavailable. Changes are not saved.\n", "消息本地存储异常，更改尚未保存。\n", "訊息本機儲存異常，變更尚未儲存。\n") + $0 } ?? ""
        errorLabel.isHidden = error == nil; retry.isHidden = error == nil
        footer.stringValue = error != nil || router.messageHasUnpersistedMessages ? copy.text("Unsaved messages are available for this run only. Retry local storage.", "未保存的消息仅本次可见，请重试本地存储。", "未儲存的訊息僅本次可見，請重試本機儲存。") : copy.text("Messages are saved on this device and remain after restart.", "消息保存在本机，重启后仍可查看。", "訊息儲存在本機，重新啟動後仍可查看。")
        renderDetail(); needsLayout = true
        layoutSubtreeIfNeeded()
    }
    func numberOfRows(in tableView: NSTableView) -> Int { rows.count }
    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? { MessageRowView() }
    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard rows.indices.contains(row) else { return nil }
        let id = NSUserInterfaceItemIdentifier("message.cell")
        let cell = tableView.makeView(withIdentifier: id, owner: self) as? MessageListCell ?? MessageListCell(frame: NSRect(x: 0, y: 0, width: max(150, tableView.bounds.width), height: tableView.rowHeight))
        cell.identifier = id; cell.render(rows[row], date: dates.string(from: rows[row].createdAt), unread: copy.text("Unread", "未读", "未讀"), read: copy.text("Read", "已读", "已讀")); return cell
    }
    func tableViewSelectionDidChange(_ notification: Notification) {
        openSelectedMessage()
    }
    private func openSelectedMessage() {
        guard !rendering, rows.indices.contains(table.selectedRow) else { return }
        let record = rows[table.selectedRow]; selectedKey = record.key; showingDetail = true
        // Refresh restores this selection without marking another row as read.
        _ = router.markMessageRead(record.key); refresh()
    }
    private func addDetail(_ text: String, size: CGFloat = 12, secondary: Bool = false, id: String? = nil) -> NSTextField {
        let label = QuotaSettingsStyle.label(text, size: size, secondary: secondary)
        if let id { label.identifier = .init(id) }
        detail.addSubview(label); detailParts.append(label)
        return label
    }
    private func renderDetail() {
        pendingDetailOrigin = renderedKey == selectedKey ? detailScroll.contentView.bounds.origin : .zero
        renderedKey = selectedKey
        detail.subviews.forEach { $0.removeFromSuperview() }; detailParts = []
        guard let key = selectedKey, let record = router.messageHistory.first(where: { $0.key == key }) else {
            _ = addDetail(copy.text("Select a message to read its details", "选择一条消息查看详情", "選擇一則訊息查看詳細內容"), size: 14, secondary: true); return
        }
        let title = addDetail(record.title, size: 20, id: "messages.detail.title"); title.font = .systemFont(ofSize: 20, weight: .semibold)
        _ = addDetail(dates.string(from: record.createdAt) + " · " + (record.readAtMilliseconds == nil ? copy.text("Unread", "未读", "未讀") : copy.text("Read", "已读", "已讀")), size: 11, secondary: true)
        let category: String
        switch record.category {
        case .quotaExhausted: category = copy.text("Quota exhausted", "额度耗尽", "額度耗盡")
        case .quotaRecovered: category = copy.text("Quota recovered", "额度恢复", "額度恢復")
        case .quotaLow: category = copy.text("Quota low", "额度偏低", "額度偏低")
        case .bankExpiring72h, .bankExpiring24h: category = copy.text("Bank expiry", "Bank 到期提醒", "Bank 到期提醒")
        case .updateAvailable: category = copy.text("Update available", "软件有新版本", "軟體有新版本")
        }
        _ = addDetail(copy.text("Category: ", "类别：", "類別：") + category, size: 11, secondary: true, id: "messages.detail.category")
        if record.key.epoch != nil && record.key.epoch != router.currentMessageEpoch { _ = addDetail(copy.text("Earlier session · recorded quota snapshot", "历史会话 · 以下为当时的额度记录", "歷史工作階段 · 以下為當時的額度記錄"), size: 11, secondary: true) }
        let channels = NotificationChannel.allCases.filter { record.channels.contains($0) }.map { c in
            switch c { case .bubble: return copy.text("Bubble", "气泡通知", "氣泡通知"); case .system: return copy.text("System", "系统通知", "系統通知"); case .mobile: return copy.text("Mobile", "手机推送", "手機推播") }
        }.joined(separator: "  ·  ")
        _ = addDetail(copy.text("Configured channels: ", "提醒渠道：", "提醒管道：") + channels, size: 11, secondary: true)
        _ = addDetail(record.body, size: 14, id: "messages.detail.body")
        _ = addDetail(copy.text("This is the message as recorded at the time. View current quota for the latest status.", "以上为消息产生时的记录，最新状态请查看当前额度。", "以上為訊息產生時的記錄，最新狀態請查看目前額度。"), size: 11, secondary: true)
        if !router.isMessagePersisted(record.key) { _ = addDetail(copy.text("Not saved to disk yet", "尚未保存到磁盘", "尚未儲存至磁碟"), size: 11, secondary: true) }
        let latest = SettingsAccentButton(frame: .zero)
        configure(latest, title: record.category == .updateAvailable ? copy.text("View update", "查看更新", "查看更新") : copy.text("View current quota", "查看当前额度", "查看目前額度"), id: "messages.latest", action: #selector(latestTapped))
        latest.isEnabled = record.category == .updateAvailable ? router.openUpdates != nil : router.openDetails != nil
        let read = SettingsAccentButton(frame: .zero); configure(read, title: copy.text("Mark as read", "标为已读", "標為已讀"), id: "messages.markRead", action: #selector(readTapped))
        read.isEnabled = record.readAtMilliseconds == nil && router.messageStorageError == nil
        let delete = SettingsAccentButton(frame: .zero); configure(delete, title: copy.text("Delete", "删除", "刪除"), id: "messages.delete", action: #selector(deleteTapped))
        delete.isEnabled = router.messageStorageError == nil
        for button in [latest, read, delete] { detail.addSubview(button); detailParts.append(button) }
    }
    @objc private func allReadTapped() { _ = router.markAllMessagesRead(); refresh() }
    @objc private func clearReadTapped() { _ = router.clearReadMessages(); refresh() }
    @objc private func backTapped() { showingDetail = false; needsLayout = true; layoutSubtreeIfNeeded() }
    @objc private func retryTapped() { _ = router.retryMessageStorage(); refresh() }
    @objc private func readTapped() { if let selectedKey { _ = router.markMessageRead(selectedKey) }; refresh() }
    @objc private func deleteTapped() { if let selectedKey { _ = router.deleteMessage(selectedKey) }; refresh() }
    @objc private func latestTapped() { if let selectedKey, let record = router.messageHistory.first(where: { $0.key == selectedKey }) { _ = router.openMessageLatest(record) } }
    override func layout() {
        let width = bounds.width, height = bounds.height, margin: CGFloat = 16
        logo.frame = NSRect(x: margin, y: 12, width: 28, height: 28); brand.frame = NSRect(x: 52, y: 15, width: 125, height: 24)
        brand.isHidden = width < 600; heading.frame = NSRect(x: width < 600 ? 58 : (width-240)/2, y: 13, width: width < 600 ? max(100,width-80) : 240, height: 28)
        let clearWidth = max(92, ceil(clearRead.intrinsicContentSize.width))
        let actionWidth = max(100, ceil(allRead.intrinsicContentSize.width))
        let actionsTotal = actionWidth + 8 + clearWidth
        unreadCount.frame = NSRect(x: margin, y: 65, width: max(80, width - 2 * margin - actionsTotal - 12), height: 20)
        clearRead.frame = NSRect(x: width - margin - clearWidth, y: 53, width: clearWidth, height: 40)
        allRead.frame = NSRect(x: clearRead.frame.minX - 8 - actionWidth, y: 53, width: actionWidth, height: 40)
        var top: CGFloat = 102
        if !errorLabel.isHidden {
            errorLabel.preferredMaxLayoutWidth = max(100,width-2*margin)
            let needed = errorLabel.cell?.cellSize(forBounds: NSRect(x: 0,y: 0,width: width-2*margin,height: 200)).height ?? 32
            let h = min(96,max(32,ceil(needed))); errorLabel.frame = NSRect(x:margin,y:top,width:width-2*margin,height:h)
            retry.frame = NSRect(x:margin,y:top+h+4,width:retry.intrinsicContentSize.width,height:40); top += h+56
        }
        let compact = width < 760, detailVisible = !compact || (showingDetail && selectedKey != nil)
        back.isHidden = !compact || !detailVisible
        if !back.isHidden { back.frame = NSRect(x:margin,y:top,width:back.intrinsicContentSize.width,height:40); top += 46 }
        let bodyHeight = max(50,height-top-48), bodyWidth = max(100,width-2*margin)
        let leftWidth = compact ? bodyWidth : min(340,max(280,bodyWidth*0.38))
        listScroll.isHidden = compact && detailVisible; detailScroll.isHidden = !detailVisible; divider.isHidden = compact
        listScroll.frame = NSRect(x:margin,y:top,width:leftWidth,height:bodyHeight)
        table.setFrameSize(NSSize(width: listScroll.contentSize.width, height: table.frame.height))
        table.tableColumns.first?.width = max(100,listScroll.contentSize.width - 8)
        let rightX = compact ? margin : margin+leftWidth+14
        detailScroll.frame = NSRect(x:rightX,y:top,width:compact ? bodyWidth : max(100,width-margin-rightX),height:bodyHeight)
        divider.frame = NSRect(x:margin+leftWidth+6,y:top,width:1,height:bodyHeight)
        empty.isHidden = !rows.isEmpty || listScroll.isHidden
        empty.frame = NSRect(x:margin+10,y:top+30,width:leftWidth-20,height:60)
        let documentWidth = max(100,detailScroll.contentSize.width), textWidth = max(64,documentWidth-36)
        var y: CGFloat = 18
        for part in detailParts {
            let h: CGFloat, w: CGFloat
            if let label = part as? NSTextField {
                label.preferredMaxLayoutWidth = textWidth
                h = max(18,ceil(label.cell?.cellSize(forBounds:NSRect(x:0,y:0,width:textWidth,height:100000)).height ?? 18)); w = textWidth
            } else { h = part.intrinsicContentSize.height; w = min(textWidth,ceil(part.intrinsicContentSize.width)) }
            part.frame = NSRect(x:18,y:y,width:w,height:h); y += h+12
        }
        detail.setFrameSize(NSSize(width:documentWidth,height:max(detailScroll.contentSize.height,y+6)))
        if let origin = pendingDetailOrigin {
            detailScroll.contentView.scroll(to:NSPoint(x:0,y:min(origin.y,max(0,detail.bounds.height-detailScroll.contentSize.height))))
            detailScroll.reflectScrolledClipView(detailScroll.contentView); pendingDetailOrigin = nil
        }
        footer.frame = NSRect(x:margin,y:max(top+bodyHeight+12,height-28),width:bodyWidth,height:22)
        super.layout()
    }
    override func viewDidChangeEffectiveAppearance() { super.viewDidChangeEffectiveAppearance(); refreshColors() }
    private func refreshColors() {
        wantsLayer = true
        effectiveAppearance.performAsCurrentDrawingAppearance { layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor }
        table.backgroundColor = .controlBackgroundColor
    }
}

@MainActor private final class MessageListCell: NSTableCellView {
    private let card = NSView()
    private var isUnread = false
    private let dot = NSTextField(labelWithString: "●")
    private let icon = NSImageView()
    private let name = NSTextField(labelWithString: "")
    private let summary = NSTextField(labelWithString: "")
    private let stamp = NSTextField(labelWithString: "")
    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        let column = NSStackView(); column.orientation = .vertical; column.alignment = .leading; column.spacing = 4
        for field in [name,summary,stamp] { field.lineBreakMode = .byTruncatingTail; field.maximumNumberOfLines = 1; field.translatesAutoresizingMaskIntoConstraints = false; column.addArrangedSubview(field); field.widthAnchor.constraint(equalTo:column.widthAnchor).isActive = true }
        name.identifier = .init("messages.row.title"); summary.identifier = .init("messages.row.summary")
        name.font = .systemFont(ofSize:13); summary.font = .systemFont(ofSize:11); summary.textColor = .secondaryLabelColor
        stamp.font = .systemFont(ofSize:10); stamp.textColor = .secondaryLabelColor; dot.font = .systemFont(ofSize:10); dot.textColor = .systemBlue
        card.identifier = .init("messages.row.card"); card.wantsLayer = true; card.translatesAutoresizingMaskIntoConstraints = false; addSubview(card)
        let row = NSStackView(views:[dot,icon,column]); row.orientation = .horizontal; row.alignment = .centerY; row.spacing = 8; row.translatesAutoresizingMaskIntoConstraints = false; card.addSubview(row)
        NSLayoutConstraint.activate([card.leadingAnchor.constraint(equalTo:leadingAnchor,constant:5),card.trailingAnchor.constraint(equalTo:trailingAnchor,constant:-5),card.topAnchor.constraint(equalTo:topAnchor,constant:4),card.bottomAnchor.constraint(equalTo:bottomAnchor,constant:-4),row.leadingAnchor.constraint(equalTo:card.leadingAnchor,constant:10),row.trailingAnchor.constraint(equalTo:card.trailingAnchor,constant:-10),row.topAnchor.constraint(equalTo:card.topAnchor,constant:6),row.bottomAnchor.constraint(equalTo:card.bottomAnchor,constant:-6),dot.widthAnchor.constraint(equalToConstant:8),icon.widthAnchor.constraint(equalToConstant:22),icon.heightAnchor.constraint(equalToConstant:22)])
    }
    required init?(coder: NSCoder) { nil }
    override func viewDidChangeEffectiveAppearance() { super.viewDidChangeEffectiveAppearance(); updateCardAppearance() }
    override func layout() { super.layout(); updateCardAppearance(); card.layer?.shadowPath = CGPath(roundedRect: card.bounds, cornerWidth: 10, cornerHeight: 10, transform: nil) }
    private func updateCardAppearance() {
        guard let layer = card.layer else { return }
        let dark = effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        layer.cornerRadius = 10; layer.masksToBounds = false
        layer.backgroundColor = isUnread ? NSColor(calibratedWhite: dark ? 0.22 : 0.95, alpha: 1).cgColor : NSColor.clear.cgColor
        layer.shadowColor = NSColor.black.cgColor; layer.shadowOpacity = isUnread ? (dark ? 0.30 : 0.12) : 0
        layer.shadowRadius = 3; layer.shadowOffset = CGSize(width: 0, height: -1)
    }
    func render(_ record: MessageCenterRecord, date: String, unread: String, read: String) {
        isUnread = record.readAtMilliseconds == nil
        name.font = .systemFont(ofSize: 13, weight: isUnread ? .semibold : .regular)
        summary.font = .systemFont(ofSize: 11, weight: isUnread ? .semibold : .regular)
        updateCardAppearance()
        name.stringValue = record.title; summary.stringValue = record.body.replacingOccurrences(of:"\n",with:" "); stamp.stringValue = date
        dot.stringValue = record.readAtMilliseconds == nil ? "●" : ""; dot.setAccessibilityLabel(record.readAtMilliseconds == nil ? unread : read)
        let symbol: String
        switch record.category { case .quotaLow,.quotaExhausted: symbol = "exclamationmark.circle"; case .quotaRecovered: symbol = "arrow.clockwise.circle"; case .bankExpiring72h,.bankExpiring24h: symbol = "calendar.badge.clock"; case .updateAvailable: symbol = "arrow.up.circle" }
        icon.image = NSImage(systemSymbolName:symbol,accessibilityDescription:nil); icon.contentTintColor = .systemBlue
        setAccessibilityLabel((record.readAtMilliseconds == nil ? unread : read) + ": " + record.title + ", " + date)
    }
}
