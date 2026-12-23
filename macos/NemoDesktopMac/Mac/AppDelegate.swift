import AppKit
import SwiftUI

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var window: NSWindow?
    private var statusItem: NSStatusItem?
    private var hostToggle: NSMenuItem?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let content = ContentView()
            .frame(minWidth: 900, minHeight: 640)
        let hosting = NSHostingView(rootView: content)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1020, height: 700),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered, defer: false)
        window.title = "NM Desktop"
        window.center()
        window.contentView = hosting
        window.isReleasedWhenClosed = false
        window.makeKeyAndOrderFront(nil)
        self.window = window

        setupMenuBar()
        NSApp.activate(ignoringOtherApps: true)
    }

    private func setupMenuBar() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.title = "NM"
        item.button?.toolTip = "NM Desktop"
        let menu = NSMenu()
        hostToggle = NSMenuItem(title: "允许连接本机", action: #selector(toggleHost), keyEquivalent: "")
        hostToggle?.target = self
        menu.addItem(hostToggle!)
        let show = NSMenuItem(title: "显示主窗口", action: #selector(showWindow), keyEquivalent: "")
        show.target = self
        menu.addItem(show)
        menu.addItem(NSMenuItem.separator())
        let quit = NSMenuItem(title: "退出 NM Desktop", action: #selector(quit), keyEquivalent: "q")
        quit.target = self
        menu.addItem(quit)
        item.menu = menu
        statusItem = item
    }

    @MainActor @objc private func toggleHost() {
        let model = NetworkModel.shared
        if model.hostRunning {
            model.stopHost()
            hostToggle?.title = "允许连接本机"
        } else {
            model.startHost()
            hostToggle?.title = "停止本机连接"
        }
    }

    @objc private func showWindow() {
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    @MainActor @objc private func quit() {
        NetworkModel.shared.stopHost()
        NetworkModel.shared.closeView()
        NSApp.terminate(nil)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        showWindow()
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        NetworkModel.shared.stopHost()
    }
}
