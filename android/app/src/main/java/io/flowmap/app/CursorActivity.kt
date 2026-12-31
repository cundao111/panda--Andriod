package io.flowmap.app

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.*
import android.os.Bundle
import android.view.*
import android.widget.*
import java.io.File
import java.io.InputStream
import java.net.URL
import javax.net.ssl.HttpsURLConnection

fun Context.cursorFile()=File(filesDir,"pointer.png")
fun Context.readCursor():Bitmap? = cursorFile().takeIf{it.isFile}?.let{BitmapFactory.decodeFile(it.path)}

class PointerShape(ctx: Context, var bitmap: Bitmap?):View(ctx) {
    private val brush=Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
    override fun onDraw(canvas: Canvas){
        val rect=Rect(0,0,width,height)
        bitmap?.let { canvas.drawBitmap(it,null,rect,brush);return }
        val path=Path().apply{
            moveTo(width*.12f,height*.08f);lineTo(width*.84f,height*.58f)
            lineTo(width*.54f,height*.59f);lineTo(width*.4f,height*.9f);close()
        }
        brush.color=mint;brush.style=Paint.Style.FILL;canvas.drawPath(path,brush)
        brush.style=Paint.Style.STROKE;brush.strokeWidth=3f;brush.color=ink;canvas.drawPath(path,brush)
    }
}

class CursorActivity: Activity(){
    private lateinit var view:PointerShape
    private lateinit var store:Store
    private lateinit var state:TextView
    private var hx=.12f
    private var hy=.08f
    private var current:Bitmap?=null
    private var dirty=false
    override fun onCreate(saved:Bundle?){
        super.onCreate(saved)
        store=Store(this)
        val box=stack().apply{setPadding(dp(22),dp(50),dp(22),dp(42))}
        setContentView(ScrollView(this).apply{setBackgroundColor(paper);addView(box)})
        box.item(label("游戏光标",26,ink,true))
        box.item(label("在图上轻触实际点击位置。仅对成功取得控制权的独立鼠标生效，在游戏编辑器的快捷设置中开启。",14,muted))
        hx=store.prefs.getFloat("hx",hx);hy=store.prefs.getFloat("hy",hy)
        current=readCursor()
        view=PointerShape(this,current)
        val preview=FrameLayout(this).apply{background=round(Color.WHITE)}
        val dot=View(this).apply{background=round(Color.RED)}
        val side=dp(180)
        preview.addView(view,FrameLayout.LayoutParams(side,side,Gravity.CENTER))
        preview.addView(dot,FrameLayout.LayoutParams(dp(8),dp(8),Gravity.CENTER))
        state=label("",14,sea)
        fun update(){
            dot.translationX=(hx-.5f)*side;dot.translationY=(hy-.5f)*side
            state.text="热点   ${(hx*100).toInt()}%   /   ${(hy*100).toInt()}%"
        }
        view.setOnTouchListener{_,e->
            hx=(e.x/side).coerceIn(0f,1f);hy=(e.y/side).coerceIn(0f,1f);update();true
        }
        update()
        box.item(preview);box.item(state)
        box.row(btn("浅底"){preview.background=round(Color.WHITE)},btn("深底"){preview.background=round(ink)})
        box.row(btn("本地图片"){
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE),44)
        },btn("HTTPS 图片"){
            val field=EditText(this).apply{hint="https://";setSingleLine()}
            android.app.AlertDialog.Builder(this).setTitle("载入不超过 2 MiB 的图片").setView(field)
                .setPositiveButton("载入"){_,_->
                    val url=field.text.toString().trim()
                    fetch {
                        val conn=URL(url).openConnection() as HttpsURLConnection
                        conn.connectTimeout=5000;conn.readTimeout=6000;conn.instanceFollowRedirects=false
                        conn.inputStream
                    }
                }.setNegativeButton("取消",null).show()
        })
        var size=store.prefs.getInt("pointerSize",32)
        val sizeLabel=label("大小  $size dp")
        box.item(sizeLabel)
        box.item(SeekBar(this).apply{
            max=64;progress=size-16
            setOnSeekBarChangeListener(object:SeekBar.OnSeekBarChangeListener{
                override fun onProgressChanged(v:SeekBar,n:Int,user:Boolean){size=n+16;sizeLabel.text="大小  $size dp"}
                override fun onStartTrackingTouch(v:SeekBar){}
                override fun onStopTrackingTouch(v:SeekBar){}
            })
        })
        box.row(btn("内置箭头"){current=null;dirty=true;view.bitmap=null;view.invalidate();hx=.12f;hy=.08f;update()},
            btn("保存",true){
                runCatching{
                    if(dirty){
                        val bm=current
                        if(bm==null)cursorFile().delete() else {
                            val tmp=File(filesDir,"pointer.new")
                            tmp.outputStream().use{check(bm.compress(Bitmap.CompressFormat.PNG,100,it))}
                            check(tmp.renameTo(cursorFile()))
                        }
                    }
                    store.prefs.edit().putFloat("hx",hx).putFloat("hy",hy).putInt("pointerSize",size).apply()
                    finish()
                }.onFailure { toast("未能保存光标") }
            })
    }
    @Deprecated("Document picker callback")
    override fun onActivityResult(req:Int,code:Int,data:Intent?){
        super.onActivityResult(req,code,data)
        val uri=data?.data ?:return
        if(req==44&&code==RESULT_OK)fetch{requireNotNull(contentResolver.openInputStream(uri))}
    }
    private fun fetch(open:()->InputStream){
        state.text="正在载入图片…"
        kotlin.concurrent.thread{
            val result=runCatching{
                val bytes=ByteArray(2097153)
                var n=0
                open().use { input->
                    while(n<bytes.size){val size=input.read(bytes,n,bytes.size-n);if(size<0)break;n+=size}
                }
                require(n<bytes.size)
                val options=BitmapFactory.Options().apply{inJustDecodeBounds=true}
                BitmapFactory.decodeByteArray(bytes,0,n,options)
                require(options.outWidth in 1..2048 && options.outHeight in 1..2048)
                val source= requireNotNull(BitmapFactory.decodeByteArray(bytes,0,n))
                Bitmap.createScaledBitmap(source,256,256,true)
            }
            runOnUiThread {
                result.onSuccess{current=it;dirty=true;view.bitmap=it;view.invalidate();state.text="已载入，轻触图片设置热点"}
                    .onFailure{state.text="载入失败，请检查链接、格式和尺寸（最大 2048 × 2048）"}
            }
        }
    }
}
