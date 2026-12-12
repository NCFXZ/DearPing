use super::*;

pub(super) fn clear_orphaned_active(inner: &mut InnerState) -> bool {
    let orphaned=inner.active_popup.as_ref().map_or(false,|p| !p.is_preview && (
        p.origin_contact_id.as_ref().map_or(false,|id|!inner.persisted.contacts.iter().any(|c|c.id==*id)) ||
        (p.source_kind==PopupSourceKind::ScheduledReminder && !inner.persisted.reminders.iter().any(|r|r.id==p.id))));
    if orphaned { inner.active_popup=None; }
    if let Some(active) = inner.active_popup.as_mut() {
        active.queued_remaining = pending_popup_count(&inner.persisted);
    }
    orphaned
}

impl DearPingService {
    pub(super) fn handle_contact_sync_started(&self) {
        let snapshot={
            let mut inner=self.inner.lock().unwrap();
            inner.contact_waiting=inner.persisted.contacts.iter().filter_map(room_subscription_for_contact).map(|r|r.room_id).collect();
            // A public friend inbox alone has no contact revocations to await.
            if inner.contact_waiting.is_empty() { return; }
            devices::defer_sync_popup(&mut inner);
            let _=self.save_inner(&mut inner);build_snapshot(&inner)
        };
        let _=self.events_tx.send(ServiceEvent::PopupDismissed);self.emit_state_changed(snapshot);
    }

    pub(super) fn handle_contact_caught_up(&self, room_id:String) {
        let (authorize,next,snapshot)={
            let mut inner=self.inner.lock().unwrap();
            let checkpoint=inner.clone();
            let authorize=!inner.persisted.device_sync.removed && !inner.persisted.revoked_pairings.contains_key(&room_id) &&
                inner.persisted.contacts.iter().filter_map(room_subscription_for_contact).any(|r|r.room_id==room_id);
            if authorize { inner.contact_waiting.remove(&room_id); }
            let next=if authorize { pop_next_pending_popup(&mut inner,Utc::now().timestamp_millis()) }else{None};
            if self.save_transaction(&mut inner,checkpoint).is_err() { return; }
            (authorize,next,build_snapshot(&inner))
        };
        if authorize { self.transport.activate_contact(room_id); }
        if let Some(popup)=next { let _=self.events_tx.send(ServiceEvent::PopupTriggered(popup)); }
        self.emit_state_changed(snapshot);
    }

    pub(super) fn handle_pairing_revoked(&self, room_id:String) {
        let (snapshot,dismissed)={
            let mut inner=self.inner.lock().unwrap();
            if inner.persisted.device_sync.removed || inner.persisted.revoked_pairings.contains_key(&room_id) { return; }
            let Some(secret)=inner.persisted.contacts.iter().find_map(|c| room_subscription_for_contact(c).filter(|r|r.room_id==room_id).map(|_|c.pairing_secret.clone())) else{return;};
            inner.persisted.revoked_pairings.insert(room_id,secret);
            device_sync::purge_revoked_contacts(&mut inner.persisted);
            let dismissed=clear_orphaned_active(&mut inner);
            // On a disk error remain stopped in memory; retained control is rechecked
            // before contact data after restart. Never authorize a revoked room.
            let _=self.save_inner(&mut inner);(build_snapshot(&inner),dismissed)
        };
        self.reconfigure_sync_transport();
        if dismissed { let _=self.events_tx.send(ServiceEvent::PopupDismissed); }
        self.emit_state_changed(snapshot);
    }
}
