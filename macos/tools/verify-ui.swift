// Local WebKit rendering checks. Build with:
// xcrun swiftc -module-cache-path /tmp/dearping-ui-swift-cache macos/tools/verify-ui.swift -o /tmp/dearping-verify-ui
// Run /tmp/dearping-verify-ui [output-directory] while Vite listens on 127.0.0.1:1420.
// Set DEARPING_UI_SHADOW_ONLY=1 for four native-shell shadow comparison scenes.
// DEARPING_UI_CAMERA_ONLY=1 also needs the device_lab example on port 1430 with a fresh temporary data directory.
// DEARPING_UI_ORIGIN selects another loopback server; DEARPING_UI_SCENARIO_FILTER selects one scene.
// This uses isolated, in-memory website data and never opens the production data directory.
import AppKit
import WebKit

struct Scenario {
    let name: String
    let width: CGFloat
    let height: CGFloat
    let suffix: String
    let language: String
    let dark: Bool
    let actions: [String]
    let captureDelay: TimeInterval
    let actionDelay: TimeInterval
    let reduced: Bool
    let setup: String?
    init(name: String, width: CGFloat, height: CGFloat, suffix: String, language: String, dark: Bool,
         actions: [String], captureDelay: TimeInterval = 0.35, actionDelay: TimeInterval = 0.35, reduced: Bool = false,
         setup: String? = nil) {
        self.name = name; self.width = width; self.height = height; self.suffix = suffix
        self.language = language; self.dark = dark; self.actions = actions
        self.captureDelay = captureDelay; self.actionDelay = actionDelay; self.reduced = reduced; self.setup = setup
    }
}

func click(_ selector: String) -> String {
    let quoted = String(data: try! JSONSerialization.data(withJSONObject: selector, options: .fragmentsAllowed), encoding: .utf8)!
    return "(() => { const e = document.querySelector(\(quoted)); if (!e) throw new Error('Missing selector: ' + \(quoted)); e.click(); return true; })()"
}

let settings = click(".dp-topbar-icon-btn")
let people = click(".dp-topbar-pair-btn")
let activity = click(".dp-topbar-btn")
let profile = click(".dp-settings-view .dp-segment-btn:nth-of-type(2)")
let scenarios: [Scenario] = {
    if ProcessInfo.processInfo.environment["DEARPING_UI_QUICK_SEND_REVIEW"] == "1" {
        let mac = "document.documentElement.dataset.platform='macos';document.documentElement.dataset.backdrop='solid';document.documentElement.dataset.autostartSupported='supported';document.documentElement.dataset.screenShareSuppression='supported';document.documentElement.dataset.globalShortcutSupported='supported';true"
        let verifyReorderedReply = """
        (()=>{
          const split=document.querySelector('.dp-island-split');
          const reply=document.querySelector('.dp-island-btn.reply');
          const ack=document.querySelector('.dp-island-btn.ack');
          if(!split||!reply||!ack)throw Error('Missing split/reply/ack buttons');
          const sr=split.getBoundingClientRect(), rr=reply.getBoundingClientRect(), ar=ack.getBoundingClientRect();
          if(!(sr.right<=rr.left+1 && rr.right<=ar.left+1))throw Error('Expected order [snooze, reply, ack], got x='+JSON.stringify({snooze:[sr.left,sr.right],reply:[rr.left,rr.right],ack:[ar.left,ar.right]}));
          if(document.querySelector('.dp-island-reply-context'))throw Error('Redundant .dp-island-reply-context should be removed');
          const input=document.querySelector('.dp-island-reply-input');
          if(!input)throw Error('Missing reply input');
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,'好哒，马上就去喝水！');
          input.dispatchEvent(new Event('input',{bubbles:true}));
          return true;
        })()
        """
        let openShortcutsPage = """
        (()=>{
          const row=[...document.querySelectorAll('.dp-utility-row')].find(b=>b.textContent.includes('快捷键')||b.textContent.includes('Shortcuts'));
          if(!row)throw Error('Missing Shortcuts row in Settings');
          row.click();
          return true;
        })()
        """
        let verifyDefaultPill = """
        (()=>{
          const pill=document.querySelector('.dp-shortcut-pill');
          if(!pill)throw Error('Missing shortcut pill');
          const keys=[...pill.querySelectorAll('.dp-shortcut-key')].map(e=>e.textContent.trim());
          if(keys.join(' ')!=='⌃ ⇧ Space')throw Error('Expected ⌃ ⇧ Space, got '+JSON.stringify(keys));
          return true;
        })()
        """
        let holdModifiers = """
        (()=>{
          const pill=document.querySelector('.dp-shortcut-pill');
          if(!pill)throw Error('Missing shortcut pill');
          pill.click();
          setTimeout(()=>{
            window.dispatchEvent(new KeyboardEvent('keydown',{key:'Shift',code:'ShiftLeft',ctrlKey:true,shiftKey:true,bubbles:true,cancelable:true}));
          }, 40);
          return true;
        })()
        """
        let recordShiftCmdR = """
        (()=>{
          const pill=document.querySelector('.dp-shortcut-pill');
          if(!pill)throw Error('Missing shortcut pill');
          pill.click();
          setTimeout(()=>{
            window.dispatchEvent(new KeyboardEvent('keydown',{key:'r',code:'KeyR',metaKey:true,shiftKey:true,bubbles:true,cancelable:true}));
          }, 40);
          return true;
        })()
        """
        let verifyRecordedCmdShiftR = """
        (()=>{
          const pill=document.querySelector('.dp-shortcut-pill');
          const keys=[...pill.querySelectorAll('.dp-shortcut-key')].map(e=>e.textContent.trim());
          if(keys.join(' ')!=='⇧ ⌘ R')throw Error('Expected ⇧ ⌘ R after recording, got '+JSON.stringify(keys));
          return true;
        })()
        """
        let verifyQuickSendDefault = """
        (()=>{
          const target=document.querySelector('.dp-island-qs-name');
          const input=document.querySelector('.dp-island-qs-input');
          if(!target||!input)throw Error('Missing Quick-Send controls');
          if(target.textContent.trim()!=='妈妈')throw Error('Expected last-sent default recipient 妈妈, got '+target.textContent);
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,'晚上七点一起吃火锅吗？');
          input.dispatchEvent(new Event('input',{bubbles:true}));
          return true;
        })()
        """
        let verifyQuickSendMenuOpen = """
        (()=>{
          const menu=document.querySelector('.dp-island-qs-menu');
          if(!menu)throw Error('Missing Quick-Send recipient menu');
          const opts=[...menu.querySelectorAll('[role=menuitem]')];
          if(opts.length<3)throw Error('Expected at least 3 contacts in menu, got '+opts.length);
          const mr=menu.getBoundingClientRect();
          if(mr.bottom>308-4)throw Error('Recipient menu clipped bottom of 308px canvas: '+mr.bottom);
          return true;
        })()
        """
        let notch = "?popup-shape=notch&popup-inset=38&camera-width=185&camera-height=38"
        let capsule = "?popup-shape=capsule&popup-inset=32&camera-width=112&camera-height=24&camera-top=8"
        return [
            Scenario(name: "qs-reply-reordered-plain", width: 520, height: 308, suffix: "/?popup-shape=plain#popup", language: "zh-CN", dark: true, actions: [click(".dp-island-btn.reply"), verifyReorderedReply], captureDelay: 0.65, actionDelay: 0.55),
            Scenario(name: "qs-settings-general-dark", width: 418, height: 534, suffix: "/", language: "zh-CN", dark: true, actions: [mac, settings]),
            Scenario(name: "qs-settings-shortcuts-dark", width: 418, height: 534, suffix: "/", language: "zh-CN", dark: true, actions: [mac, settings, openShortcutsPage, verifyDefaultPill]),
            Scenario(name: "qs-settings-shortcuts-light", width: 418, height: 534, suffix: "/", language: "zh-CN", dark: false, actions: [mac, settings, openShortcutsPage, verifyDefaultPill]),
            Scenario(name: "qs-settings-shortcuts-recording-dark", width: 418, height: 534, suffix: "/", language: "zh-CN", dark: true, actions: [mac, settings, openShortcutsPage, holdModifiers], captureDelay: 0.25, actionDelay: 0.25),
            Scenario(name: "qs-settings-shortcuts-recorded-dark", width: 418, height: 534, suffix: "/", language: "zh-CN", dark: true, actions: [mac, settings, openShortcutsPage, recordShiftCmdR, verifyRecordedCmdShiftR], captureDelay: 0.3, actionDelay: 0.3),
            Scenario(name: "qs-island-plain", width: 520, height: 308, suffix: "/?popup-shape=plain#popup&demo=quick-send", language: "zh-CN", dark: true, actions: [verifyQuickSendDefault], captureDelay: 0.65, actionDelay: 0.45),
            Scenario(name: "qs-island-notch", width: 520, height: 308, suffix: "/\(notch)#popup&demo=quick-send", language: "zh-CN", dark: true, actions: [verifyQuickSendDefault], captureDelay: 0.65, actionDelay: 0.45),
            Scenario(name: "qs-island-capsule", width: 520, height: 308, suffix: "/\(capsule)#popup&demo=quick-send", language: "zh-CN", dark: true, actions: [verifyQuickSendDefault], captureDelay: 0.65, actionDelay: 0.45),
            Scenario(name: "qs-island-menu-plain", width: 520, height: 308, suffix: "/?popup-shape=plain#popup&demo=quick-send", language: "zh-CN", dark: true, actions: [click(".dp-island-qs-target"), verifyQuickSendMenuOpen], captureDelay: 0.55, actionDelay: 0.45),
            Scenario(name: "qs-island-en-plain", width: 520, height: 308, suffix: "/?popup-shape=plain#popup&demo=quick-send", language: "en", dark: true, actions: [], captureDelay: 0.65, actionDelay: 0.45),
        ]
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_REPLY_REVIEW"] == "1" {
        let mac = "document.documentElement.dataset.platform='macos';document.documentElement.dataset.backdrop='solid';document.documentElement.dataset.autostartSupported='supported';document.documentElement.dataset.screenShareSuppression='supported';true"
        let checkButtonsFit = """
        (()=>{
          const actions=document.querySelector('.dp-island-actions');
          const body=document.querySelector('.dp-island-body');
          if(!actions||!body)throw Error('Missing island actions/body');
          const br=body.getBoundingClientRect();
          const btns=[...actions.querySelectorAll('.dp-island-btn,.dp-island-split')];
          if(btns.length<3)throw Error('Expected 3 action controls, got '+btns.length);
          const tops=new Set(btns.map(b=>Math.round(b.getBoundingClientRect().top)));
          if(tops.size!==1)throw Error('Island action buttons wrapped onto multiple lines');
          for(const b of btns){const r=b.getBoundingClientRect();if(r.left<br.left-1||r.right>br.right+1)throw Error('Action button overflowed island body');}
          return true;
        })()
        """
        let openReplyAndCheck = """
        (()=>{
          const btn=document.querySelector('.dp-island-btn.reply');
          const row=document.querySelector('.dp-island-main-row');
          if(!btn||!row)throw Error('Missing reply button or main row');
          window.__rowTopBefore=row.getBoundingClientRect().top;
          window.__shellBottomBefore=document.querySelector('[data-popup-shell]').getBoundingClientRect().bottom;
          btn.click();
          return true;
        })()
        """
        let verifyDrawerExtended = """
        (()=>{
          const row=document.querySelector('.dp-island-main-row');
          const drawer=document.querySelector('.dp-island-reply-drawer');
          const input=document.querySelector('.dp-island-reply-input');
          const send=document.querySelector('.dp-island-reply-send');
          const shell=document.querySelector('[data-popup-shell]');
          if(!drawer||!input||!send||!shell)throw Error('Reply drawer controls missing');
          const rowTopAfter=row.getBoundingClientRect().top;
          const shellRect=shell.getBoundingClientRect();
          const sendRect=send.getBoundingClientRect();
          if(Math.abs(rowTopAfter-window.__rowTopBefore)>1.0)throw Error('Main row shifted vertically when extending reply drawer: '+window.__rowTopBefore+' -> '+rowTopAfter);
          if(shellRect.bottom<=window.__shellBottomBefore+40)throw Error('Island shell did not extend downward');
          if(shellRect.bottom>308-8)throw Error('Extended shell bottom exceeded 308px canvas: '+shellRect.bottom);
          if(sendRect.bottom>shellRect.bottom-2)throw Error('Send button clipped by island shell');
          return true;
        })()
        """
        let typeReply = """
        (()=>{
          const input=document.querySelector('.dp-island-reply-input');
          if(!input){
            const s=document.querySelector('.dp-island-stage');
            const b=document.querySelector('.dp-island-btn.reply');
            throw Error('Missing reply input: '+JSON.stringify({mode:s?.dataset.mode,replyOpen:s?.dataset.replyOpen,btnDisabled:b?.disabled,expanded:b?.getAttribute('aria-expanded')}));
          }
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,'好哒，马上就去喝水！');
          input.dispatchEvent(new Event('input',{bubbles:true}));
          return true;
        })()
        """
        let verifyReplyHeaderTruncated = """
        (()=>{
          const sender=document.querySelector('.dp-island-header-sender');
          const meta=document.querySelector('.dp-island-header-meta');
          if(!sender||!meta)throw Error('Missing header sender/meta');
          if(!sender.textContent.startsWith('回复 '))throw Error('Expected 回复 header, got: '+sender.textContent);
          if(sender.scrollWidth<=sender.clientWidth)throw Error('Expected long reply header to truncate with ellipsis');
          if(sender.getBoundingClientRect().right>meta.getBoundingClientRect().left+1)throw Error('Header text overlapped timestamp');
          return true;
        })()
        """
        let verifyHistoryReplyMenu = """
        (()=>{
          const items=[...document.querySelectorAll('[role=menuitem]')].map(e=>e.textContent.trim());
          if(items[0]!=='回复'||items[1]!=='删除记录')throw Error('Expected [回复, 删除记录], got '+JSON.stringify(items));
          return true;
        })()
        """
        let verifyCreateReplyBar = """
        (()=>{
          const pill=document.querySelector('.dp-reply-context-pill');
          if(!pill)throw Error('Missing CreateView reply context pill');
          if(Math.round(pill.getBoundingClientRect().height)!==32)throw Error('Reply context pill height must be 32px, got '+pill.getBoundingClientRect().height);
          return true;
        })()
        """
        let notchGeo = "&popup-inset=32&camera-width=185&camera-height=32&camera-top=0"
        let notchTallGeo = "&popup-inset=48&camera-width=185&camera-height=38&camera-top=0"
        let capsuleGeo = "&popup-inset=32&camera-width=112&camera-height=24&camera-top=8"
        return [
            Scenario(name: "reply-plain-expanded-zh", width: 520, height: 308, suffix: "/?popup-shape=plain#popup", language: "zh-CN", dark: false, actions: [checkButtonsFit]),
            Scenario(name: "reply-plain-expanded-en", width: 520, height: 308, suffix: "/?popup-shape=plain#popup", language: "en", dark: false, actions: [checkButtonsFit]),
            Scenario(name: "reply-plain-drawer", width: 520, height: 308, suffix: "/?popup-shape=plain#popup", language: "zh-CN", dark: false, actions: [openReplyAndCheck, typeReply, verifyDrawerExtended], actionDelay: 0.65),
            Scenario(name: "reply-notch-drawer", width: 520, height: 308, suffix: "/?popup-shape=notch\(notchGeo)#popup", language: "zh-CN", dark: false, actions: [openReplyAndCheck, typeReply, verifyDrawerExtended], actionDelay: 0.65),
            Scenario(name: "reply-capsule-drawer", width: 520, height: 308, suffix: "/?popup-shape=capsule\(capsuleGeo)#popup", language: "zh-CN", dark: false, actions: [openReplyAndCheck, typeReply, verifyDrawerExtended], actionDelay: 0.65),
            Scenario(name: "reply-notch-long-drawer", width: 520, height: 308, suffix: "/?popup-shape=notch\(notchTallGeo)#popup&demo=long", language: "zh-CN", dark: false, actions: [openReplyAndCheck, verifyDrawerExtended], actionDelay: 0.65),
            Scenario(name: "reply-received-short", width: 520, height: 308, suffix: "/?popup-shape=notch\(notchGeo)#popup&demo=reply", language: "zh-CN", dark: false, actions: [checkButtonsFit]),
            Scenario(name: "reply-received-long", width: 520, height: 308, suffix: "/?popup-shape=capsule\(capsuleGeo)#popup&demo=reply-long", language: "zh-CN", dark: false, actions: [verifyReplyHeaderTruncated]),
            Scenario(name: "reply-received-en", width: 520, height: 308, suffix: "/?popup-shape=plain#popup&demo=reply", language: "en", dark: false, actions: [checkButtonsFit]),
            Scenario(name: "reply-history-menu-dark", width: 418, height: 534, suffix: "/#demo=history", language: "zh-CN", dark: true, actions: [mac, activity, click(".dp-segment-btn:nth-of-type(2)"), click(".dp-reminder-card .dp-icon-ghost-btn"), verifyHistoryReplyMenu]),
            Scenario(name: "reply-create-bar-dark", width: 418, height: 534, suffix: "/#demo=history", language: "zh-CN", dark: true, actions: [mac, activity, click(".dp-segment-btn:nth-of-type(2)"), click(".dp-reminder-card .dp-icon-ghost-btn"), click("[role=menuitem]:first-child"), verifyCreateReplyBar]),
            Scenario(name: "reply-create-bar-light", width: 418, height: 534, suffix: "/#demo=history", language: "zh-CN", dark: false, actions: [mac, activity, click(".dp-segment-btn:nth-of-type(2)"), click(".dp-reminder-card .dp-icon-ghost-btn"), click("[role=menuitem]:first-child"), verifyCreateReplyBar]),
            Scenario(name: "reply-settings-dark", width: 418, height: 534, suffix: "/", language: "zh-CN", dark: true, actions: [mac, settings]),
        ]
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_FRIEND_NOTICES"] == "1" {
        return ["request", "accepted"].flatMap { kind in
            [false, true].map { compact in
                Scenario(name: "friend-\(kind)-\(compact ? "compact" : "expanded")", width: 520, height: 224,
                    suffix: "/?popup-shape=notch&popup-inset=32&camera-width=185&camera-height=32&camera-top=0#popup&demo=\(kind)\(compact ? "&compact" : "")",
                    language: "zh-CN", dark: true, actions: [])
            }
        }
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_RELEASE_EDGES"] == "1" {
        let mac="document.documentElement.dataset.platform='macos';document.documentElement.dataset.backdrop='solid';document.documentElement.dataset.autostartSupported='supported';true"
        let apiModule="import(performance.getEntriesByType('resource').find(e=>new URL(e.name).pathname==='/src/api.ts')?.name||'/src/api.ts')"
        let badDate="\(apiModule).then(async({api})=>{await api.createReminder({title:'Damaged local date',target_contact_id:'self',schedule:{type:'once',date:'999999999-12-31',time:'11:00'}});window.dateReady=true;});true"
        let calendarReady="(()=>{const title=document.querySelector('.dp-date-pop-title');if(!window.dateReady||!title||/NaN|Invalid/.test(title.textContent)||document.querySelectorAll('.dp-cal-day').length<28)throw Error('Invalid persisted date crashed the calendar');return true})()"
        let corruptSync="\(apiModule).then(({api})=>{api.updateSyncSettings=()=>Promise.reject(new Error('file:///private/do-not-leak'));window.faultReady=true;});true"
        let corruptAutostart="\(apiModule).then(({api})=>{api.setAutostartEnabled=()=>Promise.reject('autostart_change_failed');window.faultReady=true;});true"
        let corruptJoin="\(apiModule).then(({api})=>{api.joinMyDevices=()=>Promise.reject('invalid_device_code');window.faultReady=true;});true"
        let safeFeedback="(()=>{const e=document.querySelector('.dp-settings-toast,.dp-error-msg');if(!window.faultReady||!e?.textContent.trim()||/invalid_device_code|autostart_change_failed|file:|do-not-leak/.test(e.textContent))throw Error('Fault feedback missing or leaked internal error');if(document.documentElement.lang==='en'&&/[一-鿿]/u.test(e.textContent))throw Error('English fault feedback was not translated');return true})()"
        let localRemove="(()=>{const sheet=document.querySelector('.dp-confirm-sheet');if(!sheet||/Unpair|解除|配对|配對/.test(sheet.textContent)||!/(Remove|移除)/.test(sheet.textContent))throw Error('Unpaired local contact removal was described as unpairing');return true})()"
        let denyClipboard="Object.defineProperty(navigator,'clipboard',{configurable:true,value:{writeText:()=>Promise.reject(new DOMException('Permission denied','NotAllowedError'))}});true"
        let clipboardFeedback="(()=>{const e=document.querySelector('.dp-toast-banner');if(!e?.textContent.trim()||/NotAllowedError|Permission denied/.test(e.textContent))throw Error('Clipboard denial did not show safe manual-copy feedback');if(document.documentElement.lang==='en'&&/[一-鿿]/u.test(e.textContent))throw Error('English clipboard feedback was not translated');return true})()"
        let typeJoin="(()=>{const e=document.querySelector('#dp-device-join');Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(e,'invalid');e.dispatchEvent(new Event('input',{bubbles:true}));return true})()"
        let fitTime="(()=>{const e=document.querySelector('.dp-time-row');window.fitTime={left:e.getBoundingClientRect().left,right:e.getBoundingClientRect().right};return true})()"
        let addTimes="(()=>{for(let i=0;i<9;i++)document.querySelector('.dp-time-section-header .dp-text-btn').click();return true})()"
        let checkTimes="(()=>{const list=document.querySelector('.dp-time-list'),card=document.querySelector('.dp-popover-card').getBoundingClientRect(),root=getComputedStyle(document.documentElement),pad=parseFloat(root.getPropertyValue('--window-pad')),bar=parseFloat(root.getPropertyValue('--scrollbar-w'));if(list.scrollHeight<=list.clientHeight)throw Error('Daily overflow fixture did not overflow');for(const row of list.querySelectorAll('.dp-time-row')){const r=row.getBoundingClientRect(),b=row.querySelector('.dp-remove-time-btn').getBoundingClientRect();if(Math.abs(r.left-window.fitTime.left)>.1||Math.abs(r.right-window.fitTime.right)>.1||b.right>list.getBoundingClientRect().right-bar-.1||r.left<card.left+pad-.1)throw Error('Daily row shifted or delete button overlapped scrollbar');}list.scrollTop=list.scrollHeight;return true})()"
        var edge: [Scenario] = []
        for lang in ["zh-CN","zh-TW","en"] {
            edge.append(Scenario(name:"edge-\(lang)-clipboard-denied",width:418,height:534,suffix:"/",language:lang,dark:true,actions:[mac,people,denyClipboard,click(".dp-friend-code-copy-btn"),clipboardFeedback]))
            edge.append(Scenario(name:"edge-\(lang)-local-contact-remove",width:418,height:534,suffix:"/",language:lang,dark:false,actions:[mac,people,click(".dp-contact-card.is-clickable"),click(".dp-settings-footer .dp-soft-btn.danger"),localRemove]))
            edge.append(Scenario(name:"edge-\(lang)-sync-failure",width:418,height:534,suffix:"/",language:lang,dark:true,actions:[mac,settings,click(".dp-settings-group:last-child .dp-utility-row"),click(".dp-text-btn-leading"),corruptSync,click(".dp-settings-footer .dp-primary-btn"),safeFeedback]))
            edge.append(Scenario(name:"edge-\(lang)-autostart-failure",width:418,height:534,suffix:"/",language:lang,dark:false,actions:[mac,settings,corruptAutostart,click(".dp-settings-body button[role=switch]"),safeFeedback]))
            edge.append(Scenario(name:"edge-\(lang)-join-failure",width:418,height:534,suffix:"/",language:lang,dark:true,actions:[mac,settings,click(".dp-settings-general .dp-utility-row"),corruptJoin,typeJoin,click(".dp-field-group > .dp-primary-btn"),safeFeedback]))
        }
        edge.append(Scenario(name:"edge-en-damaged-date",width:418,height:534,suffix:"/",language:"en",dark:true,actions:[mac,badDate,activity,click(".dp-reminder-card"),click(".dp-once-grid .dp-time-card-wrap:first-child .dp-picker-card"),calendarReady]))
        edge.append(Scenario(name:"edge-en-daily-scroll",width:418,height:534,suffix:"/",language:"en",dark:true,actions:[mac,click(".dp-create-view .dp-segment-btn:nth-of-type(2)"),fitTime,addTimes,checkTimes]))
        edge.append(Scenario(name:"edge-en-theme-dropdown",width:418,height:534,suffix:"/",language:"en",dark:false,actions:[mac,settings,click(".dp-setting-row-static .dp-select-trigger")]))
        edge.append(Scenario(name:"edge-en-language-dropdown",width:418,height:534,suffix:"/",language:"en",dark:true,actions:[mac,settings,"document.querySelectorAll('.dp-setting-row-static .dp-select-trigger')[1].click();true"]))
        let filter=ProcessInfo.processInfo.environment["DEARPING_UI_SCENARIO_FILTER"] ?? ""
        return edge.filter { filter.isEmpty || $0.name.contains(filter) }
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_POST_AUDIT"] == "1" {
        let mac="document.documentElement.dataset.platform='macos';document.documentElement.dataset.backdrop='solid';true"
        let security = """
        import(performance.getEntriesByType('resource').find(e=>new URL(e.name).pathname==='/src/api.ts')?.name||'/src/api.ts').then(async({api})=>{
          window.__uiXss=0;window.avatarValidation=[];const name='<svg/onload=window.__uiXss=1>',message='<img data-xss src=x onerror=window.__uiXss=1>';
          const png=(w,h)=>{const b=new Uint8Array(24);b.set([137,80,78,71,13,10,26,10]);b.set([73,72,68,82],12);const v=new DataView(b.buffer);v.setUint32(8,13);v.setUint32(16,w);v.setUint32(20,h);return 'data:image/png;base64,'+btoa(String.fromCharCode(...b));};
          for(const [kind,url]of [['non-image','data:image/png;base64,YWJj'],['zero',png(0,1)],['large-header',png(100000,100000)],['corrupt-compression',png(2,2)]]){
            await api.updateProfile({display_name:name,avatar_id:'girl_warm',custom_avatar_url:url});await new Promise(r=>setTimeout(r,160));const img=document.querySelector('.dp-topbar-pair-btn img');
            if(!img?.complete||!img.naturalWidth||img.getAttribute('src').startsWith('data:'))throw Error('Untrusted avatar did not fall back: '+kind);
            window.avatarValidation.push({kind,naturalWidth:img.naturalWidth,source:img.getAttribute('src')});}
          const img=document.querySelector('.dp-topbar-pair-btn img');let writes=0;const observer=new MutationObserver(records=>writes+=records.length);observer.observe(img,{attributes:true,attributeFilter:['src']});
          img.dispatchEvent(new Event('error'));img.dispatchEvent(new Event('error'));await new Promise(r=>setTimeout(r,0));observer.disconnect();if(writes)throw Error('Failed fallback avatar retried itself');
          await api.sendInstantPing({content:message,target_contact_id:'self'});window.securityMessage=message;window.securityReady=true;});true
        """
        let safeText="if(!window.securityReady||window.__uiXss!==0||document.querySelector('[data-xss]')||!document.body.textContent.includes(window.securityMessage))throw Error('User text was parsed as markup or missing');true"
        let deferSave="import(performance.getEntriesByType('resource').find(e=>new URL(e.name).pathname==='/src/api.ts')?.name||'/src/api.ts').then(({api})=>{window.auditApi=api;const original=api.updateProfile;api.updateProfile=input=>new Promise(resolve=>{original(input).then(next=>{window.finishOldSave=()=>{api.updateProfile=original;resolve(next);};});});window.deferReady=true;});true"
        let newName="(()=>{const e=document.querySelector('.dp-settings-body input.dp-text-input');if(!e)throw Error('Profile name field missing');Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(e,'Unsaved newer name');e.dispatchEvent(new Event('input',{bubbles:true}));return true})()"
        let newerPreferences="window.auditApi.patchPreferences({theme_mode:'dark'}).then(()=>window.preferenceReady=true);true"
        let guardedPreferences="if(!window.preferenceReady||document.documentElement.dataset.theme!=='dark')throw Error('Old editor snapshot rolled back newer preferences');window.preferenceGuardChecked=true;true"
        let deferContact="import(performance.getEntriesByType('resource').find(e=>new URL(e.name).pathname==='/src/api.ts')?.name||'/src/api.ts').then(({api})=>{const original=api.upsertContact;api.upsertContact=input=>new Promise(resolve=>{window.finishContactSave=async()=>{const next=await original(input);api.upsertContact=original;resolve(next);};});window.contactDeferReady=true;});true"
        let contactName="(()=>{const e=document.querySelector('#dp-contact-name');Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(e,'Frozen contact');e.dispatchEvent(new Event('input',{bubbles:true}));return true})()"
        let contactFrozen="(()=>{const controls=[...document.querySelectorAll('#dp-contact-name,#dp-contact-code,.dp-field-group .dp-segment-btn')];if(controls.length!==5||controls.some(e=>!e.disabled))throw Error('Saving contact left an editable field: '+controls.length);window.contactFreezeChecked=true;return true})()"
        let dog="import(performance.getEntriesByType('resource').find(e=>new URL(e.name).pathname==='/src/api.ts')?.name||'/src/api.ts').then(async({api})=>{await api.updateProfile({display_name:'Goldie',avatar_id:'xiaojinmao',custom_avatar_url:null});await api.previewPopup();window.dogReady=true;});true"
        let still="(()=>{const e=document.querySelector('.dp-island-compact-avatar .dp-avatar-host');if(!window.dogReady||e?.dataset.animationPlaying!=='false'||!e.querySelector('img')?.src.includes('-still'))throw Error('Reduced motion did not use the supplied Goldie still');return true})()"
        return [
          Scenario(name:"audit-en-date-sheet",width:418,height:534,suffix:"/",language:"en",dark:true,actions:[mac,click(".dp-create-view .dp-segment-btn:nth-of-type(3)"),click(".dp-once-grid .dp-time-card-wrap:first-child .dp-picker-card")]),
          Scenario(name:"audit-security-text-images",width:418,height:534,suffix:"/",language:"en",dark:false,actions:[mac,security,"if(!window.securityReady)throw Error('Avatar validation fixture did not complete');true",activity,click(".dp-segment-btn:nth-of-type(2)"),safeText],actionDelay:0.9),
          Scenario(name:"audit-stale-editor-save",width:418,height:534,suffix:"/",language:"en",dark:false,actions:[mac,people,profile,click(".dp-utility-row"),click(".dp-avatar-option:nth-of-type(n+2):not(.selected)"),deferSave,"if(!window.deferReady)throw Error('Deferred save fixture missing');true",click(".dp-settings-footer .dp-primary-btn"),click(".dp-topbar-back-btn"),newName,newerPreferences,"if(!window.finishOldSave)throw Error('Old save not pending');window.finishOldSave();true",guardedPreferences,click(".dp-topbar-back-btn"),"if(!document.querySelector('.dp-confirm-sheet'))throw Error('Old save cleared the newer draft guard');true"]),
          Scenario(name:"audit-contact-save-freeze",width:418,height:534,suffix:"/",language:"en",dark:false,actions:[mac,people,click(".dp-settings-section > .dp-outline-btn"),contactName,deferContact,"if(!window.contactDeferReady)throw Error('Contact defer fixture missing');true",click(".dp-settings-footer .dp-primary-btn"),contactFrozen,"if(!window.finishContactSave)throw Error('Contact save not pending');window.finishContactSave();true"]),
          Scenario(name:"audit-reduced-dog-compact",width:520,height:224,suffix:"/?popup-shape=plain#popup&compact",language:"en",dark:false,actions:[mac,dog,still],actionDelay:0.8,reduced:true),
        ]
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_DOG_ONLY"] == "1" {
        let dog = "import(performance.getEntriesByType('resource').find(e=>new URL(e.name).pathname==='/src/api.ts')?.name||'/src/api.ts').then(async({api})=>{await api.updateProfile({display_name:'小金毛',avatar_id:'xiaojinmao',custom_avatar_url:null});await api.previewPopup();window.dogReady=true;});true"
        let ready = "(()=>{const e=document.querySelector('.dp-island-compact-avatar .dp-avatar-host');if(!window.dogReady||e?.dataset.avatarId!=='xiaojinmao'||e.dataset.animationPlaying!=='true'||e.dataset.animationReady!=='true'||e.dataset.frameCount!=='80')throw Error('Compact Goldie SVG did not start its supplied idle animation');return true})()"
        return [Scenario(name:"review-dog-compact",width:520,height:224,suffix:"/?popup-shape=plain#popup&compact",language:"zh-CN",dark:false,actions:[dog,ready],actionDelay:0.8)]
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_REVIEW_ONLY"] == "1" {
        let mac = "document.documentElement.dataset.platform='macos';document.documentElement.dataset.captureProtection='unsupported';document.documentElement.dataset.screenShareSuppression='supported';document.documentElement.dataset.autostartSupported='unsupported';true"
        let accent = """
        import(performance.getEntriesByType('resource').find(e=>new URL(e.name).pathname==='/src/utils/appearance.ts')?.name||'/src/utils/appearance.ts').then(async({applySystemAppearance})=>{
          applySystemAppearance({platform:'macos',accent_color:'#808080',window_backdrop:'none',reduce_transparency:false,native_window_frame:false,popup_capture_supported:false,screen_share_suppression_supported:true});
          await new Promise(resolve=>setTimeout(resolve,220));
          const {accentContrast}=await import('/src/utils/accentPalette.ts');const button=document.querySelector('.dp-create-footer .dp-primary-btn'),disabled=button.disabled;
          const disabledText=getComputedStyle(button).color,mutedProbe=document.createElement('span');mutedProbe.style.color='var(--text-muted)';document.body.append(mutedProbe);const mutedText=getComputedStyle(mutedProbe).color;mutedProbe.remove();if(disabledText!==mutedText)throw Error('Disabled prominent text did not use text-muted');
          button.disabled=false;await new Promise(resolve=>setTimeout(resolve,220));const style=getComputedStyle(button),rgb=s=>s.match(/[0-9.]+/g).slice(0,3).map(Number),text=rgb(style.color),stops=style.backgroundImage.match(/rgb[(][^)]*[)]/g)||[];
          const contrasts=stops.map(c=>accentContrast(text,rgb(c))),enabledBackground=style.backgroundImage,enabledColor=style.color;button.disabled=disabled;
          if(contrasts.length<2||Math.min(...contrasts)<4.5)throw Error('Actual prominent gradient lost contrast: '+JSON.stringify({enabledBackground,enabledColor,text,stops,contrasts}));window.accentReview={disabledText,mutedText,text,stops,contrasts};window.accentUiReady=true;});true
        """
        let accentReady = "if(!window.accentUiReady)throw Error('Accent UI contrast check did not complete');true"
        let bottom = """
        (()=>{const card=document.querySelector('.dp-popover-card').getBoundingClientRect(),main=document.querySelector('.dp-main-content'),body=document.querySelector('.dp-settings-body');
          const bottomInset=parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--window-main-content-pad-bottom-macos'));
          if(parseFloat(getComputedStyle(main).paddingBottom)!==bottomInset||(body&&parseFloat(getComputedStyle(body).paddingBottom)!==0))throw Error('Mac inner bottom padding did not match the current design token');
          const button=document.querySelector('.dp-create-footer .dp-primary-btn')||[...body.querySelectorAll('.dp-settings-utility-card > button')].pop();
          const b=button.getBoundingClientRect();if(b.bottom>card.bottom-bottomInset+.1||Math.abs(b.bottom-(card.bottom-bottomInset))>1.1)throw Error('Last control did not preserve the current bottom margin safely: '+JSON.stringify({cardBottom:card.bottom,bottomInset,buttonText:button.textContent,buttonBottom:b.bottom,body:body?{top:body.getBoundingClientRect().top,bottom:body.getBoundingClientRect().bottom,scrollTop:body.scrollTop,scrollHeight:body.scrollHeight,clientHeight:body.clientHeight}:null}));
          const path=document.querySelector('.dp-popover-g3-border path').cloneNode();path.setAttribute('fill','black');path.style.opacity='0';document.querySelector('.dp-popover-g3-border').append(path);
          if(button.classList.contains('dp-primary-btn')){const radius=b.height/2-.5;for(const [cx,cy] of [[b.left+b.height/2,b.top+b.height/2],[b.right-b.height/2,b.top+b.height/2]])for(let a=0;a<Math.PI*2;a+=Math.PI/12){if(!path.isPointInFill(new DOMPoint(cx+Math.cos(a)*radius-card.left,cy+Math.sin(a)*radius-card.top)))throw Error('Bottom send pill was clipped by G3 contour');}}
          const walker=document.createTreeWalker(button,NodeFilter.SHOW_TEXT);let n;while(n=walker.nextNode()){if(!n.textContent.trim())continue;const r=document.createRange();r.selectNodeContents(n);for(const q of r.getClientRects())if(q.bottom>card.bottom+.1)throw Error('Bottom control text was clipped');}path.remove();
          if(body&&(!body.querySelector('[aria-label="开机自动启动心念"]')?.disabled||!body.textContent.includes('未打包测试运行')))throw Error('Unsupported test-run autostart was not disabled with explanation');if(body&&![...body.querySelectorAll('.dp-switch-label')].some(e=>e.textContent.includes('共享屏幕')))throw Error('Capture exclusion incorrectly hid sharing suppression switch');
          window.bottomReview={cardBottom:card.bottom,buttonBottom:b.bottom,mainPadding:getComputedStyle(main).paddingBottom,settingsPadding:body?getComputedStyle(body).paddingBottom:null};return true;})()
        """
        let trace = """
        (()=>{window.shellOpacityTrace=[];const start=performance.now();const tick=()=>{const s=document.querySelector('.dp-island-stage'),svg=document.querySelector('.dp-island-svg-shell'),p=document.querySelector('[data-popup-shell]');
          if(s?.dataset.mode==='closing'){const v={presence:Number(s.dataset.presenceProgress),shellOpacity:Number(getComputedStyle(svg).opacity),fill:getComputedStyle(p).fill,fillOpacity:Number(getComputedStyle(p).fillOpacity),compactOpacity:Number(getComputedStyle(document.querySelector('.dp-island-camera-compact,.dp-island-compact')).opacity)};window.shellOpacityTrace.push(v);}
          if(performance.now()-start<380)requestAnimationFrame(tick);};requestAnimationFrame(tick);document.querySelector('.dp-island-btn.ack').click();return true;})()
        """
        let avatar = "(()=>{const e=document.querySelector('.dp-island-camera-avatar .dp-avatar-host,.dp-island-compact-avatar .dp-avatar-host');if(e?.dataset.animationPlaying!=='true'||!e.querySelector('canvas'))throw Error('Compact avatar was not animated');window.compactFrame=[e.dataset.frame,e.dataset.headTransform,e.dataset.chestTransform].join('|');return true})()"
        let centralClick = "(()=>{const h=document.querySelector('.dp-island-camera-avatar .dp-avatar-host,.dp-island-compact-avatar .dp-avatar-host');if([h.dataset.frame,h.dataset.headTransform,h.dataset.chestTransform].join('|')===window.compactFrame)throw Error('Compact avatar pose did not advance');const s=document.querySelector('[data-popup-hover-surface]'),q=new URL(location.href).searchParams,y=Number(q.get('camera-top'))+Number(q.get('camera-height'))/2||16;s.dispatchEvent(new MouseEvent('click',{bubbles:true,clientX:260,clientY:y}));s.dispatchEvent(new PointerEvent('pointerover',{bubbles:true,relatedTarget:null}));s.dispatchEvent(new PointerEvent('pointerout',{bubbles:true,relatedTarget:document.body}));return true})()"
        let persist = "(()=>{if(document.querySelector('.dp-island-stage').dataset.mode!=='expanded')throw Error('Central click did not open or pointer leave retracted it');const e=document.querySelector('.dp-island-camera-avatar .dp-avatar-host,.dp-island-compact-avatar .dp-avatar-host');if(e?.dataset.animationPlaying==='true')throw Error('Hidden compact avatar kept animating');return true})()"
        let opaque = "(()=>{if(window.shellOpacityTrace.length<5||window.shellOpacityTrace.some(v=>v.shellOpacity!==1||v.fill!=='rgb(0, 0, 0)'||v.fillOpacity!==1||v.compactOpacity!==0))throw Error('Dismiss shell became translucent or compact content returned');return true})()"
        var review = [
          Scenario(name: "review-main-bottom", width: 418, height: 534, suffix: "/", language: "zh-CN", dark: true, actions: [mac,accent,accentReady,bottom], actionDelay: 0.65),
          Scenario(name: "review-settings-bottom", width: 418, height: 534, suffix: "/", language: "zh-CN", dark: true,
            actions: [mac,settings,"document.querySelector('.dp-settings-body').scrollTop=1e6;true",bottom]),
        ]
        for shape in ["plain","notch","capsule"] {
          let geometry=shape=="plain" ? "" : shape=="capsule" ? "&popup-inset=32&camera-width=112&camera-height=24&camera-top=8" : "&popup-inset=32&camera-width=185&camera-height=32&camera-top=0"
          review.append(Scenario(name:"review-opaque-\(shape)",width:520,height:224,suffix:"/?popup-shape=\(shape)\(geometry)#popup&compact&opaque",language:"zh-CN",dark:false,actions:[avatar,centralClick,persist,trace,opaque],actionDelay:0.65))
        }
        let filter = ProcessInfo.processInfo.environment["DEARPING_UI_SCENARIO_FILTER"] ?? ""
        return review.filter { filter.isEmpty || $0.name.contains(filter) }
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_DENSITY_ONLY"] == "1" {
        let scroll = "(()=>{const e=document.querySelector('.dp-island-message-scroll');if(!e?.classList.contains('is-scrollable')||e.clientHeight!==60||e.scrollHeight<=e.clientHeight)throw Error('Long text lost its 60px scroll viewport');window.longInnerHeight=document.querySelector('.dp-island-inner').offsetHeight;e.scrollTop=e.scrollHeight;return true})()"
        let stable = "(()=>{const e=document.querySelector('.dp-island-message-scroll');if(document.querySelector('.dp-island-inner').offsetHeight!==window.longInnerHeight||e.scrollTop<=0)throw Error('Scrolling changed full shell height');return true})()"
        return [
            Scenario(name: "density-notch", width: 520, height: 224,
                suffix: "/?popup-shape=notch&popup-inset=32&camera-width=185&camera-height=32&camera-top=0#popup", language: "zh-CN", dark: false, actions: []),
            Scenario(name: "density-capsule", width: 520, height: 224,
                suffix: "/?popup-shape=capsule&popup-inset=32&camera-width=112&camera-height=24&camera-top=8#popup", language: "zh-CN", dark: false, actions: []),
            Scenario(name: "density-plain-long", width: 520, height: 224,
                suffix: "/?popup-shape=plain#popup&demo=long", language: "zh-CN", dark: false, actions: [scroll, stable]),
        ]
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_HOVER_ONLY"] == "1" {
        var hovered: [Scenario] = []
        let remember = "window.testUnreadId=document.querySelector('.dp-island-stage').dataset.notificationId;window.closedBounds=document.querySelector('[data-popup-shell]').getBBox();true"
        let enter = "document.querySelector('[data-popup-hover-surface]').dispatchEvent(new PointerEvent('pointerover',{bubbles:true,relatedTarget:null}));window.hoverStarted=performance.now();true"
        let leave = "document.querySelector('[data-popup-hover-surface]').dispatchEvent(new PointerEvent('pointerout',{bubbles:true,relatedTarget:document.body}));true"
        let preview = "(()=>{const s=document.querySelector('.dp-island-stage');if(s.dataset.hoverState!=='preview'||s.dataset.mode!=='compact'||s.querySelector('.dp-island-inner'))throw Error('Hover preview leaked message');const b=document.querySelector('[data-popup-shell]').getBBox();if(b.width<=window.closedBounds.width+1||b.height<=window.closedBounds.height+1)throw Error('Immediate hover swell missing');return true})()"
        let expanded = "(()=>{const s=document.querySelector('.dp-island-stage');if(s.dataset.mode!=='expanded'||s.dataset.expandedBy!=='click')throw Error('Click did not open');return true})()"
        let compact = "(()=>{const s=document.querySelector('.dp-island-stage');if(s.dataset.mode!=='compact'||s.dataset.notificationId!==window.testUnreadId||s.querySelector('.dp-island-inner,.dp-island-actions'))throw Error('Contraction lost unread notification or leaked content');return true})()"
        for shape in ["plain", "notch", "capsule"] {
            let geometry = shape == "plain" ? "" : shape == "capsule" ? "&popup-inset=32&camera-width=112&camera-height=24&camera-top=8" : "&popup-inset=32&camera-width=185&camera-height=32&camera-top=0"
            let suffix = "/?popup-shape=\(shape)\(geometry)#popup&compact"
            hovered.append(Scenario(name: "hover-\(shape)-preview", width: 520, height: 224, suffix: suffix,
                language: "zh-CN", dark: false, actions: [remember, enter, preview], captureDelay: 0.06, actionDelay: 0.06))
            hovered.append(Scenario(name: "hover-\(shape)-held", width: 520, height: 224, suffix: suffix,
                language: "zh-CN", dark: false, actions: [remember, enter, preview], captureDelay: 2.1, actionDelay: 0.06))
            hovered.append(Scenario(name: "hover-\(shape)-full", width: 520, height: 224, suffix: suffix,
                language: "zh-CN", dark: false, actions: [remember, enter, preview, click("[data-camera-wing],.dp-island-compact"), expanded], actionDelay: 0.65))
            hovered.append(Scenario(name: "hover-\(shape)-returned", width: 520, height: 224, suffix: suffix,
                language: "zh-CN", dark: false, actions: [remember, enter, preview, leave, compact], actionDelay: 0.65))
        }
        let suffix = "/?popup-shape=notch&popup-inset=32&camera-width=185&camera-height=32#popup&compact"
        let pin = "document.querySelector('.dp-island-inner').dispatchEvent(new PointerEvent('pointerdown',{bubbles:true}));true"
        let outside = "document.body.dispatchEvent(new MouseEvent('mousedown',{bubbles:true,clientX:5,clientY:220}));true"

        hovered.append(Scenario(name: "hover-click-leave-outside-returned", width: 520, height: 224, suffix: suffix,
            language: "zh-CN", dark: false, actions: [remember, enter, preview, click("[data-camera-wing],.dp-island-compact"), expanded, pin, leave, compact, click("[data-camera-wing='left']"), outside, compact], actionDelay: 0.65))
        hovered.append(Scenario(name: "hover-escape-returned", width: 520, height: 224, suffix: suffix,
            language: "zh-CN", dark: false, actions: [remember, click("[data-camera-wing='left']"),
                "window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));true", compact], actionDelay: 0.65))
        hovered.append(Scenario(name: "hover-menu-outside-guard", width: 520, height: 224, suffix: suffix,
            language: "zh-CN", dark: false, actions: [remember, click("[data-camera-wing='left']"),
                click(".dp-island-btn.snooze-more"), outside,
                "(()=>{if(document.querySelector('.dp-island-stage').dataset.mode!=='expanded'||document.querySelector('.dp-island-menu'))throw Error('Outside menu click collapsed the unread card');return true})()",
                outside, compact], actionDelay: 0.65))
        hovered.append(Scenario(name: "hover-auto-persists", width: 520, height: 224,
            suffix: suffix.replacingOccurrences(of: "&compact", with: ""), language: "zh-CN", dark: false,
            actions: ["true", "(()=>{const s=document.querySelector('.dp-island-stage');if(s.dataset.mode!=='expanded'||s.dataset.expandedBy!=='auto')throw Error('Fresh automatic expansion retracted without enter/leave');return true})()"], actionDelay: 0.65))
        hovered.append(Scenario(name: "hover-auto-leave-outside-returned", width: 520, height: 224,
            suffix: suffix.replacingOccurrences(of: "&compact", with: ""), language: "zh-CN", dark: false,
            actions: [remember, enter, leave, "if(document.querySelector('.dp-island-stage').dataset.mode!=='expanded')throw Error('Pointer leave closed an automatic full popup');true", outside, compact], actionDelay: 0.65))
        return hovered
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_CAMERA_ONLY"] == "1" {
        var cameras: [Scenario] = []
        let privacy = """
        (()=>{const s=document.querySelector('.dp-island-stage');if(s.dataset.mode!=='compact'||s.querySelector('.dp-island-inner,.dp-island-actions')||s.innerText.includes('记得喝水'))throw Error('Compact state leaked message content');return true})()
        """
        let wings = """
        (()=>{const a=[...document.querySelectorAll('[data-camera-wing]')];if(a.length!==2)throw Error('Missing camera wings');const q=new URL(location.href).searchParams,w=Number(q.get('camera-width')),t=Number(q.get('camera-top')),h=Number(q.get('camera-height'));for(const e of a){const r=e.getBoundingClientRect();if(r.left<12||r.right>508||r.top<t||r.bottom>t+h||!(r.right<=260-w/2-8||r.left>=260+w/2+8))throw Error('Camera wing overlaps cutout');}const p=document.querySelector('[data-popup-shell]').getAttribute('d');if((p.match(/M /g)||[]).length!==1||(p.match(/Z/g)||[]).length!==1)throw Error('Camera background must be one continuous silhouette');return true})()
        """
        let expanded = """
        (()=>{const s=document.querySelector('.dp-island-stage');if(s.dataset.mode!=='expanded'||!s.querySelector('.dp-island-inner,.dp-island-actions')||!s.innerText.includes('记得喝水'))throw Error('Wing click failed to expand message');return true})()
        """
        let recordTransition = """
        (()=>{window.cameraTransition=[];window.cameraTransitionErrors=[];const started=performance.now();
          const q=new URL(location.href).searchParams,s=document.querySelector('.dp-island-stage');
          const safe=Math.max(Number.parseFloat(s.style.getPropertyValue('--island-content-inset'))||0,Number(q.get('camera-top'))+Number(q.get('camera-height')));
          const sample=()=>{const inner=document.querySelector('.dp-island-inner');if(inner&&Number(getComputedStyle(inner).opacity)>0){
            const walker=document.createTreeWalker(inner,NodeFilter.SHOW_TEXT);let node,min=Infinity;
            while(node=walker.nextNode()){if(!node.textContent.trim())continue;const r=document.createRange();r.selectNodeContents(node);
              for(const b of r.getClientRects())if(b.width&&b.height){min=Math.min(min,b.top);if(b.top<safe-.1)window.cameraTransitionErrors.push({text:node.textContent,top:b.top,safe});}}
            window.cameraTransition.push({elapsed:performance.now()-started,minTextTop:min,safe});}
            if(performance.now()-started<1000)requestAnimationFrame(sample);};requestAnimationFrame(sample);return true;})()
        """
        for shape in ["notch", "capsule"] {
            let width = shape == "capsule" ? 112 : 185
            let geometry = shape == "capsule" ? "camera-width=112&camera-height=24&camera-top=8" : "camera-width=185&camera-height=32&camera-top=0"
            let suffix = "/?popup-shape=\(shape)&popup-inset=32&\(geometry)#popup&compact"
            cameras.append(Scenario(name: "camera-\(shape)-compact", width: 520, height: 224, suffix: suffix,
                language: "zh-CN", dark: false, actions: [privacy, wings]))
            for side in ["left", "right"] {
                cameras.append(Scenario(name: "camera-\(shape)-expand-\(side)", width: 520, height: 224, suffix: suffix,
                    language: "zh-CN", dark: false, actions: [privacy, wings, recordTransition, click("[data-camera-wing='\(side)']"), expanded],
                    captureDelay: 0.65))
            }
            cameras.append(Scenario(name: "camera-\(shape)-wide-fallback-compact", width: 520, height: 224,
                suffix: suffix.replacingOccurrences(of: "camera-width=\(width)", with: "camera-width=480"),
                language: "zh-CN", dark: false, actions: [privacy,
                  "(()=>{const e=document.querySelector('.dp-island-compact');if(!e||e.getBoundingClientRect().top<32)throw Error('Unsafe camera fallback');return true})()"] ))
        }
        cameras.append(Scenario(name: "camera-plain-compact", width: 520, height: 224,
            suffix: "/?popup-shape=plain#popup&compact", language: "zh-CN", dark: false, actions: [privacy]))
        cameras.append(Scenario(name: "camera-plain-expand", width: 520, height: 224,
            suffix: "/?popup-shape=plain#popup&compact", language: "zh-CN", dark: false,
            actions: [privacy, click(".dp-island-compact"), expanded]))
        cameras.append(Scenario(name: "camera-capsule-floating-compact", width: 520, height: 224,
            suffix: "/?popup-shape=capsule&popup-inset=32&camera-width=112&camera-height=24&camera-top=8#popup&compact",
            language: "zh-CN", dark: false, actions: [privacy,
                "(()=>{const a=[...document.querySelectorAll('[data-camera-wing]')];if(a.length!==2)throw Error('Missing floating camera wings');for(const e of a){const r=e.getBoundingClientRect();if(r.top!==8||r.height!==24||!(r.right<=196||r.left>=324))throw Error('Unsafe floating camera wings');}const b=document.querySelector('[data-popup-shell]').getBBox();if(b.y!==4||b.height!==32||(b.width<266||b.width>268))throw Error('Incorrect simulated floating island proportion');if(!document.querySelector('.dp-island-compact-name')?.textContent||!document.querySelector('.dp-island-camera-wing .dp-island-compact-right > span:last-child')?.textContent)throw Error('Capsule labels missing');return true})()"] ))
        cameras.append(Scenario(name: "camera-capsule-short-fallback-compact", width: 520, height: 224,
            suffix: "/?popup-shape=capsule&popup-inset=32&camera-width=112&camera-height=20&camera-top=8#popup&compact",
            language: "zh-CN", dark: false, actions: [privacy,
                "(()=>{const e=document.querySelector('.dp-island-compact');if(!e||e.getBoundingClientRect().top<32)throw Error('Unsafe short camera fallback');return true})()"] ))
        let receiveLongNickname = """
        const {labRequest} = await import('/src/dev/deviceLabApi.ts');
        const nickname = 'Christopher Charlotte Alexandra Williams';
        const content = 'Long sender name UI verification';
        const receiver = await labRequest('d', 'get_app_state');
        const peer = receiver.contacts.find(contact => contact.id === 'partner-default');
        if (!peer?.pairing_secret) throw Error('Start device_lab with a fresh temporary data directory');
        const previous = receiver.active_popup;
        if (previous) {
          if (previous.message !== content || previous.origin_contact_id !== peer.id || previous.is_preview) {
            throw Error('Unexpected notification in the device lab');
          }
          await labRequest('d', 'acknowledge_popup', {expected: {id: previous.id, occurrence_key: previous.occurrence_key}});
        }
        await labRequest('d', 'upsert_contact', {input: {...peer, name: ''}});
        await labRequest('d', 'patch_preferences', {patch: {language: 'en', auto_expand_popup: false}});
        await labRequest('c', 'update_profile', {input: {display_name: nickname, avatar_id: 'boy_beanie'}});
        const sent = await labRequest('c', 'send_instant_ping', {input: {content, target_contact_id: 'partner-default'}});
        const id = sent.instant_pings[0].id;
        for (let attempt = 0; attempt < 80; attempt++) {
          const popup = await labRequest('d', 'get_active_popup');
          if (popup?.id === id) {
            if (popup.is_preview || popup.origin_contact_id !== peer.id || popup.sender_name !== nickname || popup.auto_expand) {
              throw Error('Received notice did not have the long friend nickname in compact mode');
            }
            window.longSenderNotice = {id, nickname};
            return;
          }
          await new Promise(resolve => setTimeout(resolve, 100));
        }
        throw Error('Timed out waiting for the isolated friend message');
        """
        let ellipsis = """
        (() => {
          const notice = window.longSenderNotice;
          const stage = document.querySelector('.dp-island-stage');
          const name = stage?.querySelector('.dp-island-compact-name');
          const controls = [...(stage?.querySelectorAll('[data-camera-wing], .dp-island-compact') ?? [])];
          const labels = controls.map(control => control.getAttribute('aria-label'));
          if (!notice || stage?.dataset.notificationId !== notice.id || stage?.dataset.mode !== 'compact' ||
              name?.textContent !== notice.nickname || getComputedStyle(name).textOverflow !== 'ellipsis' ||
              name.scrollWidth <= name.clientWidth || !labels.length ||
              labels.some(label => label !== `New message from ${notice.nickname}, click to expand`)) {
            throw Error('Long friend nickname was not visibly truncated with its full accessibility label');
          }
          window.senderNameReview = {notice, labels, visibleWidth: name.clientWidth, textWidth: name.scrollWidth};
          return true;
        })()
        """
        for (shape, geometry) in [("plain", ""), ("notch", "&popup-inset=32&camera-width=185&camera-height=32"),
                                   ("capsule", "&popup-inset=32&camera-width=112&camera-height=24&camera-top=8")] {
            cameras.append(Scenario(name: "camera-\(shape)-english-long-compact", width: 520, height: 224,
                suffix: "/?device-lab=d&popup-shape=\(shape)\(geometry)#popup", language: "en", dark: false,
                actions: [ellipsis], setup: receiveLongNickname))
        }
        let filter = ProcessInfo.processInfo.environment["DEARPING_UI_SCENARIO_FILTER"] ?? ""
        return cameras.filter { filter.isEmpty || $0.name.contains(filter) }
    }
    if ProcessInfo.processInfo.environment["DEARPING_UI_SHADOW_ONLY"] == "1" {
        var comparisons: [Scenario] = []
        for dark in [false, true] {
            for phase in ["before", "after"] {
                let platform = phase == "after" ? "macos" : "windows"
                // Match the native opaque card; retain the shared test wallpaper behind its transparent margins.
                let appearance = "document.documentElement.dataset.backdrop='solid';document.documentElement.dataset.platform='\(platform)';true"
                comparisons.append(Scenario(name: "shadow-\(dark ? "dark" : "light")-\(phase)", width: 418, height: 534,
                    suffix: "/", language: "zh-CN", dark: dark, actions: [appearance]))
            }
        }
        return comparisons
    }
    var items: [Scenario] = []
    let pages: [(String, [String])] = [
        ("send-now", []),
        ("send-daily", [click(".dp-create-view .dp-segment-btn:nth-of-type(2)")]),
        ("send-once", [click(".dp-create-view .dp-segment-btn:nth-of-type(3)")]),
        ("settings", [settings]),
        ("devices", [settings, click(".dp-settings-general .dp-utility-row")]),
        ("sync", [settings, click(".dp-settings-group:last-child .dp-utility-row")]),
        ("people", [people]),
        ("profile", [people, profile]),
        ("avatar", [people, profile, click(".dp-utility-row")]),
        ("contact", [people, click(".dp-contact-card.is-clickable")]),
        ("reminders", [activity]),
        ("history", [activity, click(".dp-segment-btn:nth-of-type(2)")]),
    ]
    if ProcessInfo.processInfo.environment["DEARPING_UI_FULL_AUDIT"] == "1" {
        let mac="document.documentElement.dataset.platform='macos';document.documentElement.dataset.backdrop='solid';document.documentElement.dataset.autostartSupported='unsupported';document.documentElement.dataset.screenShareSuppression='supported';true"
        for language in ["zh-CN","zh-TW","en"] { for dark in [false,true] { for (name,actions) in pages {
            items.append(Scenario(name:"audit-\(language)-\(dark ? "dark":"light")-\(name)",width:418,height:534,suffix:"/",language:language,dark:dark,actions:[mac]+actions))
        } } }
        for language in ["zh-CN","zh-TW","en"] { for shape in ["plain","notch","capsule"] {
            let geometry=shape=="plain" ? "" : shape=="notch" ? "&popup-inset=32&camera-width=185&camera-height=32&camera-top=0" : "&popup-inset=32&camera-width=112&camera-height=24&camera-top=8"
            for demo in ["short","long","compact","menu"] {
                let hash=demo=="long" ? "#popup&demo=long" : demo=="compact" ? "#popup&compact" : "#popup"
                let actions=demo=="menu" ? [click(".dp-island-btn.snooze-more")] : []
                items.append(Scenario(name:"audit-\(language)-popup-\(shape)-\(demo)",width:520,height:224,suffix:"/?popup-shape=\(shape)\(geometry)\(hash)",language:language,dark:false,actions:actions))
            }
        } }
        for language in ["zh-CN","zh-TW","en"] {
            items.append(Scenario(name:"audit-\(language)-update-error",width:418,height:534,suffix:"/#update-demo=error",language:language,dark:true,actions:[mac,settings,"document.querySelector('.dp-settings-body').scrollTop=1e6;true"]))
        }
        for shape in ["plain","notch","capsule"] {
            let geometry=shape=="plain" ? "" : shape=="notch" ? "&popup-inset=32&camera-width=185&camera-height=32" : "&popup-inset=32&camera-width=112&camera-height=24&camera-top=8"
            items.append(Scenario(name:"audit-reduced-popup-\(shape)",width:520,height:224,suffix:"/?popup-shape=\(shape)\(geometry)#popup",language:"en",dark:false,actions:[],reduced:true))
        }
        for (name,actions) in [("time-sheet",[click(".dp-create-view .dp-segment-btn:nth-of-type(2)"),click(".dp-time-card-wrap .dp-picker-card")]),("date-sheet",[click(".dp-create-view .dp-segment-btn:nth-of-type(3)"),click(".dp-once-grid .dp-time-card-wrap:first-child .dp-picker-card")])] {
            items.append(Scenario(name:"audit-en-\(name)",width:418,height:534,suffix:"/",language:"en",dark:true,actions:[mac]+actions))
        }
        let filter=ProcessInfo.processInfo.environment["DEARPING_UI_SCENARIO_FILTER"] ?? ""
        let selected = items.filter { filter.isEmpty || $0.name.contains(filter) }
        if let start = ProcessInfo.processInfo.environment["DEARPING_UI_SCENARIO_START"],
           let position = selected.firstIndex(where: { $0.name == start }) { return Array(selected[position...]) }
        return selected
    }
    for (language, dark) in [("zh-CN", false), ("zh-TW", true), ("en", false)] {
        for (name, actions) in pages {
            items.append(Scenario(name: "\(language)-\(dark ? "dark" : "light")-\(name)", width: 418, height: 534,
                suffix: "/", language: language, dark: dark, actions: actions))
        }
    }
    for shape in ["plain", "notch", "capsule"] {
        let inset = shape == "notch" ? 32 : 0
        for demo in ["short", "long", "compact", "menu"] {
            let hash = demo == "long" ? "#popup&demo=long" : demo == "compact" ? "#popup&compact" : "#popup"
            let actions = demo == "menu" ? [click(".dp-island-btn.snooze-more")] : []
            items.append(Scenario(name: "popup-\(shape)-\(demo)", width: 520, height: 224,
                suffix: "/?popup-shape=\(shape)&popup-inset=\(inset)\(hash)", language: "zh-CN", dark: false, actions: actions))
        }
    }
    let filter = ProcessInfo.processInfo.environment["DEARPING_UI_SCENARIO_FILTER"] ?? ""
    return items.filter { filter.isEmpty || $0.name.contains(filter) }
}()

final class Verifier: NSObject, NSApplicationDelegate, WKNavigationDelegate, WKScriptMessageHandler {
    let output: URL
    var web: WKWebView!
    var window: NSWindow!
    var index = 0
    var records: [[String: Any]] = []
    var dogFirstFrame: NSBitmapImageRep?
    var errors: [String] = []
    var scenario: Scenario { scenarios[index] }

    init(output: URL) { self.output = output }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.userContentController.add(self, name: "verification")
        web = WKWebView(frame: .zero, configuration: config)
        web.navigationDelegate = self
        window = NSWindow(contentRect: NSRect(x: 100, y: 100, width: 418, height: 534),
            styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = web
        window.orderFrontRegardless()
        next()
        DispatchQueue.main.asyncAfter(deadline: .now() + (ProcessInfo.processInfo.environment["DEARPING_UI_FULL_AUDIT"] == "1" ? 600 : 240)) {
            self.fail("Rendering timed out")
        }
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        errors.append(String(describing: message.body))
    }

    func next() {
        guard index < scenarios.count else {
            writeManifest()
            print("Verified \(records.count) WebKit screenshots in \(output.path)")
            NSApplication.shared.terminate(nil)
            return
        }
        errors = []
        let current = scenario
        window.setContentSize(NSSize(width: current.width, height: current.height))
        web.frame = NSRect(x: 0, y: 0, width: current.width, height: current.height)
        window.appearance = NSAppearance(named: current.dark ? .darkAqua : .aqua)
        let language = String(data: try! JSONSerialization.data(withJSONObject: current.language, options: .fragmentsAllowed), encoding: .utf8)!
        let bootstrap = """
        // Keep the isolated browser fixture on the native Mac code path before
        // React mounts; the generic web preview has no platform in its appearance.
        \(current.name.hasPrefix("shadow-") ? "" : "document.documentElement.dataset.platform='macos';new MutationObserver(()=>{if(document.documentElement.dataset.platform!=='macos')document.documentElement.dataset.platform='macos';}).observe(document.documentElement,{attributes:true,attributeFilter:['data-platform']});")
        if(\(current.reduced ? "true":"false")){
          window.__reducedMediaEmulated=true;const originalMatchMedia=window.matchMedia.bind(window);
          window.matchMedia=q=>{const media=originalMatchMedia(q);if(q.includes('prefers-reduced-motion'))Object.defineProperty(media,'matches',{value:true});return media;};
          document.addEventListener('DOMContentLoaded',()=>{const style=document.createElement('style');style.textContent=[...document.styleSheets].flatMap(sheet=>[...sheet.cssRules]).filter(rule=>rule.type===4&&rule.conditionText.includes('prefers-reduced-motion')).flatMap(rule=>[...rule.cssRules].map(child=>child.cssText)).join(' ');document.head.append(style);});
        }
        localStorage.setItem('dearping_preview_language', \(language));
        localStorage.removeItem('dearping.send.lastWhen');
        localStorage.removeItem('dearping.send.lastTarget');
        localStorage.removeItem('dearping.send.dismissedRecent');
        localStorage.setItem('dearping_preview_auto_expand', '\(current.name.hasSuffix("compact") || current.suffix.contains("&compact") ? "false" : "true")');
        window.addEventListener('error', e => window.webkit.messageHandlers.verification.postMessage(String(e.message)));
        window.addEventListener('unhandledrejection', e => window.webkit.messageHandlers.verification.postMessage(String(e.reason)));
        const originalConsoleError = console.error;
        console.error = (...args) => { window.webkit.messageHandlers.verification.postMessage('console.error: ' + args.map(String).join(' ')); originalConsoleError.apply(console, args); };
        """
        web.configuration.userContentController.removeAllUserScripts()
        web.configuration.userContentController.addUserScript(WKUserScript(source: bootstrap, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        // A unique query forces a document navigation even when only the popup demo hash changes.
        let origin = ProcessInfo.processInfo.environment["DEARPING_UI_ORIGIN"] ?? "http://127.0.0.1:1420"
        guard let base = URLComponents(string: origin), base.scheme == "http",
            ["127.0.0.1", "localhost"].contains(base.host ?? ""), base.user == nil, base.password == nil else {
            fail("Only a local HTTP verification origin is supported"); return
        }
        var components = URLComponents(string: origin + current.suffix)!
        var query = components.queryItems ?? []
        query.append(URLQueryItem(name: "verification-case", value: current.name))
        components.queryItems = query
        web.load(URLRequest(url: components.url!))
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard let setup = scenario.setup else { waitForContent(0); return }
        webView.callAsyncJavaScript(setup, arguments: [:], in: nil, in: .page) { result in
            switch result {
            case .success: self.waitForContent(0)
            case let .failure(error): self.fail("Fixture setup failed: \(error.localizedDescription) \((error as NSError).userInfo)")
            }
        }
    }
    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { fail(error.localizedDescription) }
    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) { fail(error.localizedDescription) }

    func waitForContent(_ attempt: Int) {
        web.evaluateJavaScript("Boolean(document.querySelector('.dp-popover-card,.dp-island-stage[data-mode=expanded],.dp-island-stage[data-mode=compact]'))") { value, error in
            if error == nil && value as? Bool == true {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) { self.performAction(0) }
            } else if attempt < 80 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self.waitForContent(attempt + 1) }
            } else {
                self.web.evaluateJavaScript("JSON.stringify({body:document.body.outerHTML,html:document.documentElement.dataset,scripts:Array.from(document.scripts).map(s=>s.src)})") { value, _ in
                    let diagnostic: [String: Any] = ["page": value as? String ?? "", "errors": self.errors]
                    if let data = try? JSONSerialization.data(withJSONObject: diagnostic, options: [.prettyPrinted, .sortedKeys]) {
                        try? data.write(to: self.output.appendingPathComponent("failure.json"))
                    }
                    self.fail("No rendered UI: \(String(describing: error))")
                }
            }
        }
    }

    func performAction(_ actionIndex: Int) {
        guard actionIndex < scenario.actions.count else {
            web.evaluateJavaScript("document.documentElement.dataset.theme = '\(scenario.dark ? "dark" : "light")'") { _, _ in
                DispatchQueue.main.asyncAfter(deadline: .now() + self.scenario.captureDelay) { self.capture() }
            }
            return
        }
        web.evaluateJavaScript(scenario.actions[actionIndex]) { _, error in
            if let error = error { self.fail("\(error.localizedDescription) \((error as NSError).userInfo)"); return }
            DispatchQueue.main.asyncAfter(deadline: .now() + self.scenario.actionDelay) { self.performAction(actionIndex + 1) }
        }
    }

    func capture() {
        guard errors.isEmpty else { fail("Unhandled UI errors were recorded"); return }
        let script = """
        (()=>{
        const stage=document.querySelector('.dp-island-stage');
        if(/^audit-(zh-CN|zh-TW|en)-(light|dark)-(reminders|history)$/.test(new URL(location.href).searchParams.get('verification-case')||'')&&!document.querySelector('.dp-reminders-view'))throw Error('Activity page navigation did not complete');
        if(document.documentElement.lang!=='\(scenario.language)')throw Error('Document language did not follow the selected UI language');
        if(new URL(location.href).hash.includes('update-demo=error')){const b=document.querySelector('.dp-update-morph-btn');if(b?.title==='Network timeout'||b?.getAttribute('aria-label')!==b?.title)throw Error('Update error tooltip was not localized');}
        if(new URL(location.href).searchParams.get('verification-case')?.endsWith('-held') &&
          (stage?.dataset.mode!=='compact'||stage?.dataset.hoverState!=='preview'||performance.now()-window.hoverStarted<2000))
          throw Error('Peek was not held privately for at least two seconds');
        if(window.cameraTransitionErrors?.length)throw Error('Transition text entered the camera safe region: '+JSON.stringify(window.cameraTransitionErrors));
        const inner=document.querySelector('.dp-island-inner');
        const q=new URL(location.href).searchParams;
        const camera={width:Number(q.get('camera-width')),top:Number(q.get('camera-top')),height:Number(q.get('camera-height'))};
        const safeBottom=Math.max(Number.parseFloat(stage?.style.getPropertyValue('--island-content-inset'))||0,camera.top+camera.height);
        const textRects=[];
        if(inner){const walker=document.createTreeWalker(inner,NodeFilter.SHOW_TEXT);let node;
          while(node=walker.nextNode()){if(!node.textContent.trim())continue;const range=document.createRange();range.selectNodeContents(node);
            for(const r of range.getClientRects())if(r.width&&r.height)textRects.push({text:node.textContent,x:r.x,y:r.y,width:r.width,height:r.height});}}
        const header=document.querySelector('.dp-island-header-row,.dp-island-qs-header')?.getBoundingClientRect();
        if(camera.width>0&&stage?.dataset.mode==='expanded') {
          const quickSend=stage.dataset.quickSendOpen==='true';
          const stageRect=stage.getBoundingClientRect();
          const cameraLeft=stageRect.x+(stageRect.width-camera.width)/2;
          const cameraRight=cameraLeft+camera.width;
          // The quick-send title lives on the left wing, next to the camera.
          const obscured=textRects.some(r=>quickSend
            ? r.x<cameraRight && r.x+r.width>cameraLeft && r.y<camera.top+camera.height-.1 && r.y+r.height>camera.top+.1
            : r.y<safeBottom-.1);
          if(obscured||!header||(!quickSend&&Math.abs(header.top-safeBottom)>.1))
            throw Error('Expanded text or header entered the camera safe region: '+JSON.stringify({safeBottom,cameraLeft,cameraRight,headerTop:header?.top,textRects}));
        }
        let density=null;
        if(inner&&stage?.dataset.motionPolicy==='mac'){
          const style=getComputedStyle(inner);
          const padding={top:parseFloat(style.paddingTop),right:parseFloat(style.paddingRight),bottom:parseFloat(style.paddingBottom),left:parseFloat(style.paddingLeft)};
          const shell=document.querySelector('[data-popup-shell]').getBBox();
          if(stage.dataset.quickSendOpen==='true'){
            const qs=inner.querySelector('.dp-island-quick-send');
            const expected=Math.max(104,Math.ceil(qs.offsetHeight+padding.top+padding.bottom));
            density={padding,quickSendHeight:qs.offsetHeight,innerHeight:inner.offsetHeight,shellBottom:shell.y+shell.height};
            if(inner.offsetHeight!==expected||padding.left!==12||padding.right!==12||padding.bottom!==12||
              Math.abs(shell.y+shell.height-(inner.getBoundingClientRect().top+inner.offsetHeight))>.5)
              throw Error('Mac Quick-Send did not fit its intrinsic density frame: '+JSON.stringify({density,expected,innerTop:inner.getBoundingClientRect().top,shell}));
          } else {
            const avatar=inner.querySelector('.dp-island-avatar'),body=inner.querySelector('.dp-island-body');
            const drawer=stage.dataset.replyOpen==='true'?inner.querySelector('.dp-island-reply-drawer'):null;
            const drawerH=drawer?Math.ceil(drawer.offsetHeight+(parseFloat(getComputedStyle(drawer).marginTop)||0)):0;
            const expected=Math.ceil(Math.max(avatar.offsetHeight,body.offsetHeight)+padding.top+padding.bottom)+drawerH;
            const footer=[...inner.querySelectorAll('.dp-island-actions button')].map(e=>({text:e.textContent,bottom:e.getBoundingClientRect().bottom}));
            density={padding,avatarHeight:avatar.offsetHeight,bodyHeight:body.offsetHeight,innerHeight:inner.offsetHeight,shellBottom:shell.y+shell.height,footer};
            if(inner.offsetHeight!==expected||padding.left!==12||padding.right!==12||padding.bottom!==12||
              Math.abs(shell.y+shell.height-(inner.getBoundingClientRect().top+inner.offsetHeight))>.5||footer.some(b=>b.bottom>shell.y+shell.height-padding.bottom+.5))
              throw Error('Mac full content did not fit its intrinsic density frame: '+JSON.stringify({density,expected,innerTop:inner.getBoundingClientRect().top,shell}));
          }
        }
        const card=document.querySelector('.dp-popover-card')?.getBoundingClientRect(),layoutIssues=[];
        if(card)for(const e of document.querySelectorAll('.dp-topbar button,.dp-create-footer button,.dp-settings-footer button,.dp-sheet,.dp-select-menu')){
          const r=e.getBoundingClientRect();if(!r.width||!r.height||getComputedStyle(e).display==='none')continue;
          if(r.left<card.left-.5||r.right>card.right+.5||r.top<card.top-.5||r.bottom>card.bottom+.5)layoutIssues.push({className:e.className,x:r.x,y:r.y,width:r.width,height:r.height});
        }
        if(layoutIssues.length)throw Error('A fixed control escaped the visible card: '+JSON.stringify(layoutIssues));
        return JSON.stringify({friendNotice:stage?{notificationId:stage.dataset.notificationId,kind:stage.dataset.sourceKind,mode:stage.dataset.mode,header:document.querySelector('.dp-island-header-row')?.textContent,message:document.querySelector('.dp-island-message-scroll')?.textContent,actions:[...document.querySelectorAll('.dp-island-actions button')].map(e=>({text:e.textContent,title:e.title,disabled:e.disabled}))}:null,preferenceGuardChecked:window.preferenceGuardChecked??null,contactFreezeChecked:window.contactFreezeChecked??null,avatarValidation:window.avatarValidation??null,securityScriptRan:window.__uiXss??null,securityReady:window.securityReady??null,draftConfirmation:!!document.querySelector('.dp-confirm-sheet'),docLang:document.documentElement.lang,reducedMotionEmulated:!!window.__reducedMediaEmulated,layoutIssues,updateTooltip:document.querySelector('.dp-update-morph-btn')?.title,compactAvatar:(()=>{const e=document.querySelector('.dp-island-compact-avatar .dp-avatar-host,.dp-island-camera-avatar .dp-avatar-host');if(!e)return null;const b=e.getBoundingClientRect();return {x:b.x,y:b.y,width:b.width,height:b.height,avatar:e.dataset.avatarId,playing:e.dataset.animationPlaying,ready:e.dataset.animationReady,src:e.querySelector('img')?.src}})(),accentReview:window.accentReview??null,bottomReview:window.bottomReview??null,shellOpacityTrace:window.shellOpacityTrace??null,density,transitionSamples:window.cameraTransition??null,transitionErrors:window.cameraTransitionErrors??null,cameraSafeText:camera.width>0?{camera,safeBottom,headerTop:header?.top,textRects}:null,viewport:[innerWidth,innerHeight], title:document.querySelector('.dp-topbar-title')?.textContent,
          platform:document.documentElement.dataset.platform,
          senderNameReview:window.senderNameReview??null,
          windowShadow:document.querySelector('.dp-popover-shadow-wrap')?getComputedStyle(document.querySelector('.dp-popover-shadow-wrap')).filter:null,
          shape:document.querySelector('.dp-island-stage')?.dataset.shape,
          mode:document.querySelector('.dp-island-stage')?.dataset.mode,
          hoverElapsedMs:window.hoverStarted?performance.now()-window.hoverStarted:null,
          focus:document.activeElement?{tag:document.activeElement.tagName,className:document.activeElement.className,outline:getComputedStyle(document.activeElement).outline,focusVisible:document.activeElement.matches(':focus-visible')}:null,
          filters:Array.from(document.querySelectorAll('.dp-island-header-row,.dp-island-message-scroll,.dp-island-actions')).map(e=>({className:e.className,filter:getComputedStyle(e).filter,willChange:getComputedStyle(e).willChange})),
          hoverState:document.querySelector('.dp-island-stage')?.dataset.hoverState,
          expandedBy:document.querySelector('.dp-island-stage')?.dataset.expandedBy,
          notificationId:document.querySelector('.dp-island-stage')?.dataset.notificationId,
          compactBounds:document.querySelector('.dp-island-compact')?{width:document.querySelector('.dp-island-compact').getBoundingClientRect().width,height:document.querySelector('.dp-island-compact').getBoundingClientRect().height}:null,
          closedShellBounds:window.closedBounds?{x:window.closedBounds.x,y:window.closedBounds.y,width:window.closedBounds.width,height:window.closedBounds.height}:null,
          liveShellBounds:(()=>{const b=document.querySelector('[data-popup-shell]')?.getBBox();return b?{x:b.x,y:b.y,width:b.width,height:b.height}:null})(),
          avatars:Array.from(document.querySelectorAll('.dp-island-camera-avatar img')).map(e=>({complete:e.complete,naturalWidth:e.naturalWidth,opacity:getComputedStyle(e).opacity,rect:{x:e.getBoundingClientRect().x,y:e.getBoundingClientRect().y,width:e.getBoundingClientRect().width,height:e.getBoundingClientRect().height}})),
          cameraShell:document.querySelector('[data-camera-shell]')?.getAttribute('d'),
          wings:Array.from(document.querySelectorAll('[data-camera-wing]')).map(e=>({side:e.dataset.cameraWing,x:e.getBoundingClientRect().x,y:e.getBoundingClientRect().y,width:e.getBoundingClientRect().width,height:e.getBoundingClientRect().height})),
          inset:document.querySelector('.dp-island-stage')?.style.getPropertyValue('--island-content-inset'),
          body:document.body.innerText,
          shell:document.querySelector('.dp-island-svg-shell path[fill]')?.getAttribute('d'),
          contentTop:document.querySelector('.dp-island-inner')?.getBoundingClientRect().top});
        })()
        """
        web.evaluateJavaScript(script) { value, error in
            if let error = error { self.fail(error.localizedDescription + " " + String(describing: (error as NSError).userInfo)); return }
            var record: [String: Any] = ["name": self.scenario.name, "errors": self.errors]
            if let text = value as? String, let data = text.data(using: .utf8), let metadata = try? JSONSerialization.jsonObject(with: data) { record["ui"] = metadata }
            self.window.orderFrontRegardless()
            self.web.needsDisplay = true
            self.web.displayIfNeeded()
            let config = WKSnapshotConfiguration()
            config.afterScreenUpdates = true
            config.rect = self.web.bounds
            config.snapshotWidth = NSNumber(value: Double(self.scenario.width))
            self.web.takeSnapshot(with: config) { image, error in
                guard let image = image, let tiff = image.tiffRepresentation,
                    let bitmap = NSBitmapImageRep(data: tiff), let png = bitmap.representation(using: .png, properties: [:]) else {
                    self.fail("Snapshot failed: \(String(describing: error))"); return
                }
                if self.scenario.name.contains("dog-compact") {
                    if self.dogFirstFrame == nil {
                        self.dogFirstFrame = bitmap
                        try? png.write(to: self.output.appendingPathComponent("dog-frame-a.png"))
                        DispatchQueue.main.asyncAfter(deadline: .now() + 0.37) { self.capture() }
                        return
                    }
                    guard let ui = record["ui"] as? [String: Any], let bounds = ui["compactAvatar"] as? [String: Any],
                          let x = bounds["x"] as? Double, let y = bounds["y"] as? Double,
                          let width = bounds["width"] as? Double, let height = bounds["height"] as? Double,
                          let first = self.dogFirstFrame else { self.fail("Missing compact avatar pixel bounds"); return }
                    let scale = Double(bitmap.pixelsWide) / Double(self.scenario.width)
                    var changed = 0, compared = 0
                    for py in Int(y * scale)..<Int((y + height) * scale) {
                        for px in Int(x * scale)..<Int((x + width) * scale) {
                            guard let a = first.colorAt(x: px, y: py)?.usingColorSpace(.deviceRGB),
                                  let b = bitmap.colorAt(x: px, y: py)?.usingColorSpace(.deviceRGB) else { continue }
                            compared += 1
                            if abs(a.redComponent-b.redComponent) + abs(a.greenComponent-b.greenComponent) + abs(a.blueComponent-b.blueComponent) > 0.003 { changed += 1 }
                        }
                    }
                    if self.scenario.reduced ? changed != 0 : changed == 0 { self.fail(self.scenario.reduced ? "Reduced Goldie still changed pixels" : "Compact Goldie pixels did not change over time"); return }
                    record["dogAnimation"] = ["changedPixels":changed,"comparedPixels":compared,"minimumIntervalSeconds":0.37]
                    try? png.write(to: self.output.appendingPathComponent("dog-frame-b.png"))
                }
                do { try png.write(to: self.output.appendingPathComponent(self.scenario.name + ".png")) }
                catch { self.fail(error.localizedDescription); return }
                self.records.append(record)
                print("PASS \(self.scenario.name) \(Int(self.scenario.width))x\(Int(self.scenario.height)) errors=\(self.errors.count)")
                self.index += 1
                self.next()
            }
        }
    }

    func writeManifest() {
        let data = try! JSONSerialization.data(withJSONObject: records, options: [.prettyPrinted, .sortedKeys])
        try! data.write(to: output.appendingPathComponent("manifest.json"))
    }

    func fail(_ message: String) {
        fputs("FAIL \(index < scenarios.count ? scenario.name : "complete"): \(message) errors=\(errors)\n", stderr)
        writeManifest()
        exit(1)
    }
}

let output = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? "release-artifacts/macos-ui", isDirectory: true)
setbuf(stdout, nil)
try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let verifier = Verifier(output: output)
app.delegate = verifier
app.run()
