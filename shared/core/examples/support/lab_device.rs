use dearping_core::{domain::*,service::DearPingService,storage::{JsonFileStore,StateStore},sync::{*,mqtt::MqttSyncTransport},device_sync::DeviceWireSnapshot};
use std::{path::Path, sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}}};

pub struct GatedTransport {
    inner:Arc<MqttSyncTransport>,
    online:AtomicBool,
    config:Mutex<Option<(SyncSettings,String,Vec<RoomSubscription>)>>,
}
impl GatedTransport {
    pub fn set_online(&self,online:bool) {
        self.online.store(online,Ordering::SeqCst);
        if let Some((mut settings,id,rooms))=self.config.lock().unwrap().clone(){settings.enabled &= online;self.inner.reconfigure(settings,id,rooms);}
    }
    pub fn is_online(&self)->bool {self.online.load(Ordering::SeqCst)}
}
impl SyncTransport for GatedTransport {
    fn contact_preflight_enabled(&self)->bool{true}
    fn activate_contact(&self,room_id:String){self.inner.activate_contact(room_id);}
    fn authorize_devices(&self, id:String){self.inner.authorize_devices(id);}
    fn activate_sync(&self, id:String){self.inner.activate_sync(id);}
    fn reconfigure(&self,mut settings:SyncSettings,id:String,rooms:Vec<RoomSubscription>){
        *self.config.lock().unwrap()=Some((settings.clone(),id.clone(),rooms.clone()));settings.enabled &= self.is_online();self.inner.reconfigure(settings,id,rooms);
    }
    fn publish_state(&self,room:RoomSubscription,value:WireStateSnapshot){self.inner.publish_state(room,value);}
    fn publish_live(&self,room:RoomSubscription,value:WireLiveEvent){self.inner.publish_live(room,value);}
    fn publish_devices(&self,room:RoomSubscription,value:DeviceWireSnapshot){self.inner.publish_devices(room,value);}
    fn publish_contact_request(&self,inbox:RoomSubscription,id:String,request:Option<WireContactRequest>){self.inner.publish_contact_request(inbox,id,request);}
}
pub struct LabDevice {pub service:Arc<DearPingService>,pub transport:Arc<GatedTransport>,inbound_task:Option<tokio::task::JoinHandle<()>>}
impl LabDevice {
    /// A simulated process restart must finish the old state writer before a new
    /// host opens the same file. Merely disconnecting MQTT leaves that writer alive.
    #[allow(dead_code)]
    pub async fn shutdown(&mut self) {
        self.transport.set_online(false);
        if let Some(task)=self.inbound_task.take() {task.abort();let _=task.await;}
    }
    pub fn new(path:&Path,port:u16,name:&str)->Self {
        let store=Arc::new(JsonFileStore::new(path));let mut state=store.load().unwrap();
        state.sync_settings=SyncSettings{enabled:true,broker_host:"127.0.0.1".into(),broker_port:port,use_tls:false,username:None,password:None};
        if state.device_sync.device_name.is_empty(){state.device_sync.device_name=name.into();}
        store.save(&state).unwrap();
        let(tx,mut rx)=tokio::sync::mpsc::unbounded_channel();
        let transport=Arc::new(GatedTransport{inner:Arc::new(MqttSyncTransport::spawn(tx)),online:AtomicBool::new(true),config:Mutex::new(None)});
        let service=Arc::new(DearPingService::new(store,transport.clone()).unwrap());let svc=service.clone();
        let inbound_task=tokio::spawn(async move{while let Some(event)=rx.recv().await{svc.handle_sync_inbound(event);}});
        Self{service,transport,inbound_task:Some(inbound_task)}
    }
}
impl Drop for LabDevice {fn drop(&mut self){if let Some(task)=self.inbound_task.take(){task.abort();}}}
