//! Two real DearPing core instances, JSON stores and an encrypted MQTT loopback relay.
//! Development-only; this binary is never included in DearPing.exe.
#[path="support/mqtt_broker.rs"] mod mqtt_broker;
#[path="support/lab_device.rs"] mod lab_device;
use lab_device::LabDevice;
use serde_json::{json,Value};
use std::{collections::BTreeMap,io::{Read,Write},net::{TcpListener,TcpStream},path::PathBuf,sync::Arc,time::Duration};

fn argument(args:&Value,key:&str)->Value {args.get(key).cloned().unwrap_or(Value::Null)}
fn text(args:&Value,key:&str)->String {args.get(key).and_then(Value::as_str).unwrap_or("").to_string()}
fn decode<T:serde::de::DeserializeOwned>(v:Value)->Result<T,String>{serde_json::from_value(v).map_err(|e|e.to_string())}
fn command(device:&LabDevice,name:&str,args:Value)->Result<Value,String>{
    let svc=&device.service;
    let state=match name {
        "get_app_state"=>svc.get_snapshot(),
        "get_active_popup"=>return Ok(json!(svc.get_active_popup())),
        "create_my_device_code"=>return Ok(json!(svc.create_my_device_code(text(&args,"deviceName"))?)),
        "join_my_devices"=>svc.join_my_devices(text(&args,"code"),text(&args,"deviceName"))?,
        "rename_my_device"=>svc.rename_my_device(text(&args,"deviceName"))?,
        "remove_my_device"=>svc.remove_my_device(text(&args,"deviceId"))?,
        "send_instant_ping"=>svc.send_instant_ping(decode(argument(&args,"input"))?)?,
        "send_quick_ping"=>svc.send_quick_ping(decode(argument(&args,"input"))?)?,
        "create_reminder"=>svc.create_reminder(decode(argument(&args,"input"))?)?,
        "toggle_reminder"=>svc.toggle_reminder(&text(&args,"id"),args["enabled"].as_bool().unwrap_or(false))?,
        "update_reminder"=>svc.update_reminder(decode(argument(&args,"input"))?)?,
        "patch_reminder"=>svc.patch_reminder(decode(argument(&args,"input"))?)?,
        "delete_reminder"=>svc.delete_reminder(&text(&args,"id"))?,
        "update_profile"=>svc.update_profile(decode(argument(&args,"input"))?)?,
        "upsert_contact"=>svc.upsert_contact(decode(argument(&args,"input"))?)?,
        "patch_contact"=>svc.patch_contact(decode(argument(&args,"input"))?)?,
        "delete_contact"=>svc.delete_contact(&text(&args,"id"))?,
        "delete_history"=>svc.delete_history(text(&args,"id"))?,
        "generate_pairing_code"=>return Ok(json!(svc.generate_pairing_code())),
        "send_contact_request"=>svc.send_contact_request(decode(argument(&args,"input"))?)?,
        "accept_contact_request"=>svc.accept_contact_request_as(&text(&args,"requestId"),args["name"].as_str())?,
        "ignore_contact_request"=>svc.ignore_contact_request(&text(&args,"requestId"))?,
        "reset_friend_code"=>svc.reset_friend_code()?,
        "update_preferences"=>svc.update_preferences(decode(argument(&args,"preferences"))?)?,
        "patch_preferences"=>svc.patch_preferences(decode(argument(&args,"patch"))?)?,
        "set_autostart_enabled"=>svc.set_autostart_flag(args["enabled"].as_bool().unwrap_or(false))?,
        "preview_popup"=>return Ok(json!(svc.trigger_preview_popup(args["reminderId"].as_str().map(str::to_string)))),
        "acknowledge_popup"=>svc.acknowledge_popup_for(decode(argument(&args,"expected"))?)?,
        "snooze_popup"=>svc.snooze_popup_for(args["minutes"].as_i64(),decode(argument(&args,"expected"))?)?,
        "reply_popup"=>svc.reply_popup_for(text(&args,"content"),decode(argument(&args,"expected"))?)?,
        "set_online"=>{device.transport.set_online(args["online"].as_bool().unwrap_or(true));svc.get_snapshot()},
        _=>return Err("unsupported_lab_command".into()),
    };
    Ok(json!(state))
}

fn respond(mut stream:TcpStream,devices:&BTreeMap<String,LabDevice>)->std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut data=Vec::new();let split;
    loop {let mut buf=[0u8;4096];let n=stream.read(&mut buf)?;if n==0{return Ok(());}data.extend_from_slice(&buf[..n]);
        if let Some(at)=data.windows(4).position(|w|w==b"\r\n\r\n"){split=at+4;break;}if data.len()>32768{return Ok(());}}
    let headers=String::from_utf8_lossy(&data[..split]).to_string();
    let mut first=headers.lines().next().unwrap_or("").split_whitespace();let method=first.next().unwrap_or("");let path=first.next().unwrap_or("");
    let origin=headers.lines().find_map(|s|s.split_once(':').filter(|(k,_)|k.eq_ignore_ascii_case("origin")).map(|(_,v)|v.trim()));
    let allowed=matches!(origin,None|Some("http://localhost:1420")|Some("http://127.0.0.1:1420"));
    if !allowed {stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;return Ok(());}
    let len=headers.lines().find_map(|s|s.split_once(':').filter(|(k,_)|k.eq_ignore_ascii_case("content-length")).and_then(|(_,v)|v.trim().parse::<usize>().ok())).unwrap_or(0);
    if len>4*1024*1024 {return Ok(());}
    while data.len()<split+len{let mut buf=[0u8;8192];let n=stream.read(&mut buf)?;if n==0{return Ok(());}data.extend_from_slice(&buf[..n]);}
    let result=if method=="OPTIONS" {Ok(Value::Null)} else if method=="GET"&&path=="/health" {
        Ok(json!({"devices":devices.iter().map(|(id,d)|json!({"id":id,"online":d.transport.is_online(),"ready":d.service.get_snapshot().device_sync.ready})).collect::<Vec<_>>()}))
    } else if method=="POST" {
        let parts:Vec<_>=path.trim_matches('/').split('/').collect();
        if parts.len()==2 {if let Some(device)=devices.get(parts[0]){command(device,parts[1],serde_json::from_slice(&data[split..split+len]).unwrap_or(json!({})))}else{Err("unknown_lab_device".into())}}
        else{Err("unknown_lab_route".into())}
    } else{Err("unknown_lab_route".into())};
    let status=if result.is_ok(){"200 OK"}else{"400 Bad Request"};let body=serde_json::to_vec(&match result{Ok(value)=>json!({"ok":true,"value":value}),Err(error)=>json!({"ok":false,"error":error})}).unwrap();
    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: {}\r\nAccess-Control-Allow-Headers: content-type\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",body.len(),origin.unwrap_or("http://localhost:1420"))?;
    stream.write_all(&body)
}

#[tokio::main]
async fn main()->Result<(),Box<dyn std::error::Error>> {
    let dir=std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(||std::env::temp_dir().join("dearping-device-lab"));
    let broker=mqtt_broker::Broker::start(0)?;
    let fresh_contact_pair=!dir.join("c.json").exists() && !dir.join("d.json").exists();
    let c=LabDevice::new(&dir.join("c.json"),broker.port,"测试甲");
    let d=LabDevice::new(&dir.join("d.json"),broker.port,"测试乙");
    if fresh_contact_pair {
        let secret=dearping_core::crypto::generate_pairing_code();
        for (device,name,peer) in [(&c,"测试甲","测试乙"),(&d,"测试乙","测试甲")] {
            device.service.update_profile(dearping_core::domain::UpdateProfileInput{display_name:name.into(),avatar_id:"girl_warm".into(),custom_avatar_url:None})?;
            device.service.upsert_contact(dearping_core::domain::UpsertContactInput{id:Some("partner-default".into()),name:peer.into(),relation:dearping_core::domain::RelationKind::Friend,avatar_id:"girl_warm".into(),custom_avatar_url:None,pairing_secret:secret.clone()})?;
        }
    }
    let devices=Arc::new(BTreeMap::from([
        ("a".into(),LabDevice::new(&dir.join("a.json"),broker.port,"电脑 A")),
        ("b".into(),LabDevice::new(&dir.join("b.json"),broker.port,"电脑 B")),
        ("c".into(),c),
        ("d".into(),d),
    ]));
    let scheduler=devices.clone();tokio::spawn(async move{loop{for d in scheduler.values(){d.service.tick_scheduler();}tokio::time::sleep(Duration::from_millis(250)).await;}});
    let listener=TcpListener::bind(("127.0.0.1",1430))?;
    println!("DearPing two-device lab listening on http://127.0.0.1:1430 (loopback MQTT port {})",broker.port);
    tokio::task::spawn_blocking(move||{for stream in listener.incoming().flatten(){let devices=devices.clone();std::thread::spawn(move||{let _=respond(stream,&devices);});}}).await?;
    Ok(())
}
