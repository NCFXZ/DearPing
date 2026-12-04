import test from "node:test";
import assert from "node:assert/strict";
import { popupMenuHoveredIndex } from "../src/utils/popupMenuHover.ts";
const rows=Array.from({length:5},(_,index)=>({left:320,top:78+index*28,width:112,height:28}));
test("native pointer selects exactly the hovered snooze row, including outside the island shell",()=>{
  for(let index=0;index<rows.length;index++){
    assert.equal(popupMenuHoveredIndex({x:400,y:rows[index].top+14,inside_window:true},rows,true),index);
  }
  assert.equal(popupMenuHoveredIndex({x:400,y:106,inside_window:true},rows,true),1);
});
test("leaving, hiding, pending actions or closing menus clear native row hover",()=>{
  const inside={x:400,y:92,inside_window:true};
  assert.equal(popupMenuHoveredIndex(inside,rows,false),-1);
  assert.equal(popupMenuHoveredIndex({...inside,inside_window:false},rows,true),-1);
  assert.equal(popupMenuHoveredIndex({...inside,x:440},rows,true),-1);
  assert.equal(popupMenuHoveredIndex({...inside,y:220},rows,true),-1);
  assert.equal(popupMenuHoveredIndex(null,rows,true),-1);
});
test("non-finite input and a removed menu never retain a previous row",()=>{
  assert.equal(popupMenuHoveredIndex({x:NaN,y:92,inside_window:true},rows,true),-1);
  assert.equal(popupMenuHoveredIndex({x:400,y:Infinity,inside_window:true},rows,true),-1);
  assert.equal(popupMenuHoveredIndex({x:400,y:92,inside_window:true},[],true),-1);
});
