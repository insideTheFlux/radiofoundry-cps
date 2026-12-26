// SPDX-License-Identifier: MIT
// Copyright (c) 2026 insideTheFlux
// Writes the invented codeplug of the README's screenshots: node demo-codeplug.mjs OUT.bin (RFOUNDRY_DIR: a RadioFoundry checkout).
import { writeFileSync } from "node:fs";
const J=(process.env.RFOUNDRY_DIR||process.env.HOME+"/rfoundry")+"/site/static/js/codeplug";
const { CodeplugImage }=await import(`${J}/image.js`); const M=await import(`${J}/model.js`); const { setKind, newSystem, newHamSystem }=await import(`${J}/channelmodes.js`); const iddb=await import(`${J}/iddb.js`);
const m=M.empty(); Object.assign(m.general,{radioName:"N0CALL",dmrId:9991234,bootLine1:"Test County",bootLine2:"Demo codeplug",groupHang:3,privateHang:5});
const z=()=>Array(10).fill(0); const tone=(a)=>{const hz=z(),ms=z();a.forEach(([h,s],i)=>{hz[i]=h;ms[i]=s});return{dmr:2,fm:2,hz,ms}}; m.general.sigBegin=tone([[1000,80],[1500,80],[2000,120]]); m.general.sigEnd=tone([[1600,100],[0,40],[900,160]]);
const C=(name,id,type="group",timeslot=0)=>{const c=M.newContact({name,id});c.type=type;c.timeslot=timeslot;m.contacts.push(c);return c};
const local=C("Local",9),county=C("Test County",9001,"group",2),state=C("Statewide",9002,"group",1),chat=C("Chat 1",9003),chat2=C("Chat 2",9004),net=C("Sunday Net",9005,"group",2),emcomm=C("Emcomm",9911),ann=C("Ann N0ANN",9990101,"private"),bob=C("Bob N0BOB",9990102,"private"),all=C("All Call",16777215,"all");
const L=(name,contacts)=>{const l={number:null,name,contacts};m.rxLists.push(l);return l}; const l1=L("County TGs",[local,county,emcomm]),l2=L("Wide TGs",[state,chat,chat2,net]);
const ch=(name,rx,tx,o={})=>{const c=M.newChannel({name,rxHz:Math.round(rx*1e6),txHz:Math.round(tx*1e6),mode:o.mode??"fm"});Object.assign(c,o);m.channels.push(c);return c};
const a=[ch("County Repeater",147.0,147.6,{rxTone:"100.0",txTone:"100.0",power:9}),ch("Hilltop 2m",146.82,146.22,{txTone:"88.5",rxTone:"",power:9}),ch("Hilltop 70cm",444.5,449.5,{rxTone:"D023N",txTone:"D023N",power:9}),ch("Lakeside",145.31,144.71,{txTone:"127.3",power:6})];
const d=[ch("County DMR TG9",443.2,448.2,{mode:"dmr",colorCode:1,timeslot:2,contact:local,rxList:l1,power:9,aliasTs2:2}),ch("County DMR Net",443.2,448.2,{mode:"dmr",colorCode:1,timeslot:2,contact:net,rxList:l2,power:9}),ch("County DMR Wide",443.2,448.2,{mode:"dmr",colorCode:1,timeslot:1,contact:state,rxList:l2,power:9}),ch("DMR Simplex",441.0,441.0,{mode:"dmr",colorCode:1,timeslot:1,contact:chat,rxList:l2,power:3,aliasTs1:2,sfr:true,sfrA:3|1<<5|1<<6,sfrB:0,useLocation:true,lat:40.0,lon:-100.0})];
const s=[ch("2m Calling",146.52,146.52,{power:6}),ch("70cm Calling",446.0,446.0,{power:6}),ch("Simplex 1",146.55,146.55,{power:3}),ch("Simplex 2",446.5,446.5,{power:3})];
const y=ch("YSF Lakeside",145.17,144.57,{power:6}); setKind(m,y,103); Object.assign(y.params,{txDgid:12,rxDgid:0,txVw:false}); m.modeSettings[103]={callsign:"N0CALL"};
const p=ch("P25 Hilltop",146.94,146.34,{power:6,contact:null}); setKind(m,p,2); Object.assign(p.params,{squelch:0,rxNac:0x293,txNac:0x293}); p.contact=local;
const w=[162.4,162.425,162.45,162.475,162.5,162.525,162.55].map((f,i)=>ch(`Weather ${i+1}`,f,f,{rxOnly:true}));
const air=[ch("Air Emergency",121.5,121.5,{rxOnly:true}),ch("Air Unicom",122.8,122.8,{rxOnly:true})];
// three systems, each with a channel: a ham Tier III site that falls back to the county repeater, NXDN scrambler keys, and an AES key
const t3=newHamSystem(m,1,{name:"Ham Tier III",rxHz:443762500,txHz:448762500,site:17}); Object.assign(t3,{ownId:9991234,fallback:a[0]});
const nx=newSystem(m,4,"County NXDN"); Object.assign(nx,{ownId:1234,trafficKeys:[{id:0,seed:4711,flags:0},{id:7,seed:12345,flags:0}]});
const aes=newSystem(m,5,"County Fire AES"); aes.fields.network=7; aes.trafficKeys=[{id:9,key:Array.from({length:32},(_,i)=>(i*37+11&255).toString(16).padStart(2,"0")).join(""),flags:0}]; m.systems.push(t3,nx,aes);
const k=(name,rx,tx,kind,system,params)=>{const c=ch(name,rx,tx,{power:6});setKind(m,c,kind);c.system=system;Object.assign(c.params,params);return c}; k("Ham Trunk",443.7625,448.7625,1,t3,{}).contact=local; k("County NXDN",453.2,458.2,4,nx,{txKeyId:7}); k("Fire AES 1",453.4,458.4,5,aes,{id:9}).contact=county;
m.zones.push({name:"County",channels:[...a,...d.slice(0,3)]},{name:"DMR",channels:d},{name:"Simplex",channels:[...s,d[3]]},{name:"Digital modes",channels:[...d,y,p]},{name:"Weather",channels:w},{name:"Airband",channels:air});
m.aprs.push({number:null,name:"Mobile",ssid:9,lat:0,lon:0,path1:"WIDE1-1",path2:"WIDE2-1",symTable:"/",symCode:">",comment:"Demo",txHz:0,baud300:false,useFixed:false,qsy:false,silent:false,ambiguity:0});
let img=M.encode(m); const F=["Ann","Bob","Cara","Dan","Eve","Finn","Gail","Hugo"],T=["Lakeside","Hilltop","Springvale","Riverton"]; const recs=[...Array(1800).keys()].map(i=>({id:9990201+i,text:`N0${String.fromCharCode(65+i%26,65+(i/26|0)%26,65+(i/676|0)%26)} ${F[i%8]} ${T[i%4]}`})); iddb.write(img,recs,{format:"C"});
writeFileSync(process.argv[2],Buffer.from(img.bytes)); const b=M.decode(CodeplugImage.from(img.bytes)); console.log(b.channels.length,"channels",b.zones.length,"zones",b.iddb?.count,"names",M.validate(b).map(x=>`${x.level} ${x.code}`).join("; ")||"no problems");
