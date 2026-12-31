package io.flowmap.app

import android.app.Activity
import android.os.Bundle
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.widget.*
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.max

class CalibrationActivity:Activity(){
    private val names=listOf("A","B","X","Y","LB","RB","LT","RT","左摇杆按下","右摇杆按下","选择","开始","上","下","左","右")
    private val codes=listOf(304,305,307,308,310,311,312,313,317,318,314,315,544,545,546,547)
    private val axes=listOf(MotionEvent.AXIS_X,MotionEvent.AXIS_Y,MotionEvent.AXIS_Z,MotionEvent.AXIS_RZ)
    private val values=FloatArray(4)
    private val center=FloatArray(4)
    private val span=FloatArray(4)
    private val mapping=linkedMapOf<Int,Int>()
    private val levels=mutableListOf<SeekBar>()
    private var device:InputDevice?=null
    private var tracking=false
    private var step=-1
    private lateinit var deviceText:TextView
    private lateinit var live:TextView
    private lateinit var prompt:TextView
    private lateinit var store:Store
    private fun key()="controller:${device?.vendorId}:${device?.productId}"
    override fun onCreate(state:Bundle?){
        super.onCreate(state)
        store=Store(this)
        val box=stack().apply{setPadding(dp(20),dp(54),dp(20),dp(42))}
        setContentView(ScrollView(this).apply{setBackgroundColor(paper);addView(box)})
        box.item(label("手柄校准",26,ink,true))
        deviceText=label("拨动摇杆或按手柄按钮以识别设备",16,sea,true)
        live=label("左摇杆  0, 0     右摇杆  0, 0",14,muted)
        prompt=label("松开摇杆，记录中心，再沿两个摇杆的边缘各转一圈。",15)
        box.item(deviceText);box.item(live);box.item(prompt)
        box.row(btn("记录中心",true){
            if(device==null){toast("请先连接手柄");return@btn}
            values.copyInto(center);span.fill(0f);tracking=true
            prompt.text="请将左右摇杆分别推至边缘并转动。"
        },btn("校准按键"){
            step=0;mapping.clear();advance()
        })
        box.row(btn("跳过本键"){if(step>=0){step++;advance()}},btn("完成测试"){
            step=-1;tracking=false;prompt.text="请检查上方实时读数。未完成的轴采用系统范围，未识别按键保留原码。"
        })
        for(side in listOf("LT","RT")){
            val caption=label("$side 触发阈值 50%",14)
            box.item(caption)
            val bar=SeekBar(this).apply{
                max=90;progress=45
                setOnSeekBarChangeListener(object:SeekBar.OnSeekBarChangeListener{
                    override fun onProgressChanged(bar:SeekBar,n:Int,user:Boolean){caption.text="$side 触发阈值 ${n+5}%"}
                    override fun onStartTrackingTouch(bar:SeekBar){}
                    override fun onStopTrackingTouch(bar:SeekBar){}
                })
            }
            levels.add(bar);box.item(bar)
        }
        box.row(btn("保存",true){
            val pad=device ?: return@btn
            val buttons=JSONArray()
            mapping.forEach{(src,dst)->buttons.put(JSONArray(listOf(src,dst)))}
            val data=JSONObject().put("vendor",pad.vendorId).put("product",pad.productId)
                .put("thresholds",JSONArray(levels.map{(it.progress+5)/100.0}))
                .put("center",JSONArray(center.map{it.toDouble()}))
                .put("span",JSONArray(span.map{if(it<.2f)1.0 else it.toDouble()})).put("buttons",buttons)
            store.prefs.edit().putString(key(),data.toString()).apply()
            toast("已保存，下次进入游戏时应用");finish()
        },btn("取消"){finish()})
        box.item(btn("清除此手柄的校准"){
            if(device!=null) android.app.AlertDialog.Builder(this).setMessage("恢复此型号的系统默认映射？")
                .setPositiveButton("清除"){_,_->store.prefs.edit().remove(key()).apply();finish()}
                .setNegativeButton("取消",null).show()
        })
    }
    private fun advance(){
        if(step>=names.size){step=-1;prompt.text="逐键校准完成。请测试按键后保存。"}
        else if(step>=0)prompt.text="第 ${step+1}/${names.size} 项    按下 ${names[step]}，模拟扳机可跳过"
    }
    private fun select(id:Int):Boolean{
        val pad=InputDevice.getDevice(id) ?: return false
        if(!pad.supportsSource(InputDevice.SOURCE_GAMEPAD)&&!pad.supportsSource(InputDevice.SOURCE_JOYSTICK))return false
        if(device?.id!=id){
            device=pad
            deviceText.text="${pad.name}  ·  ${pad.vendorId}/${pad.productId}"
            mapping.clear();center.fill(0f);span.fill(0f);values.fill(0f);tracking=false
            val saved=store.prefs.getString(key(),null)?.let{JSONObject(it)}
            for((i,bar) in levels.withIndex())bar.progress=java.lang.Math.round(100*(saved?.optJSONArray("thresholds")?.optDouble(i,.5)?:.5)).toInt()-5
            if(saved!=null){
                for(i in 0..3){
                    center[i]=saved.getJSONArray("center").getDouble(i).toFloat()
                    span[i]=saved.getJSONArray("span").getDouble(i).toFloat()
                }
                val buttons=saved.getJSONArray("buttons")
                for(i in 0 until buttons.length()){val pair=buttons.getJSONArray(i);mapping[pair.getInt(0)]=pair.getInt(1)}
            }
        }
        return true
    }
    override fun dispatchGenericMotionEvent(event:MotionEvent):Boolean{
        if(!select(event.deviceId))return super.dispatchGenericMotionEvent(event)
        for(i in axes.indices){
            values[i]=event.getAxisValue(axes[i]).coerceIn(-1f,1f)
            if(tracking)span[i]=max(span[i],abs(values[i]-center[i]))
        }
        live.text=values.joinToString("   "){"%.2f".format(it)}+
            "\nLT %.2f   RT %.2f".format(event.getAxisValue(MotionEvent.AXIS_LTRIGGER),event.getAxisValue(MotionEvent.AXIS_RTRIGGER))
        return true
    }
    override fun dispatchKeyEvent(event:KeyEvent):Boolean{
        if(event.scanCode<=0||!select(event.deviceId))return super.dispatchKeyEvent(event)
        if(event.action==KeyEvent.ACTION_DOWN&&event.repeatCount==0){
            val k=event.scanCode
            if(step>=0){
                if(mapping.containsKey(k)){toast("该键已记录，请换键或跳过");return true}
                mapping[k]=codes[step++];advance()
            }
            live.text="扫描码 $k   →   ${mapping[k]?:k}"
        }
        return true
    }
}
